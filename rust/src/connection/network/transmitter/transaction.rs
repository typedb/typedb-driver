/*
 * Licensed to the Apache Software Foundation (ASF) under one
 * or more contributor license agreements.  See the NOTICE file
 * distributed with this work for additional information
 * regarding copyright ownership.  The ASF licenses this file
 * to you under the Apache License, Version 2.0 (the
 * "License"); you may not use this file except in compliance
 * with the License.  You may obtain a copy of the License at
 *
 *   http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing,
 * software distributed under the License is distributed on an
 * "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
 * KIND, either express or implied.  See the License for the
 * specific language governing permissions and limitations
 * under the License.
 */

use std::{
    collections::HashMap,
    sync::{Arc, RwLock, Weak},
    thread::sleep,
    time::Duration,
};
#[cfg(not(feature = "sync"))]
use std::{
    pin::Pin,
    task::{Context, Poll, ready},
};

use crossbeam::{atomic::AtomicCell, channel::Sender};
use futures::StreamExt;
use prost::Message;
#[cfg(not(feature = "sync"))]
use tokio::sync::oneshot::channel as oneshot;
use tokio::{
    sync::{
        mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel as unbounded_async},
        oneshot::{Sender as AsyncOneshotSender, channel as oneshot_async},
    },
    task,
};
use tonic::Streaming;
use tracing::{debug, error};
use typedb_protocol::transaction::{self, res_part::ResPart, server::Server, stream_signal::res_part::State};

#[cfg(feature = "sync")]
use super::oneshot_blocking as oneshot;
use super::response_sink::{ResponseSink, StreamResponse};
use crate::{
    Error,
    common::{Callback, Promise, RequestID, Result, box_promise, error::ConnectionError, stream::Stream},
    connection::{
        message::{QueryResponse, TransactionRequest, TransactionResponse},
        network::proto::{FromProto, IntoProto, TryFromProto},
        runtime::BackgroundRuntime,
    },
    resolve,
};

pub(in crate::connection) struct TransactionTransmitter {
    request_sink: UnboundedSender<(TransactionRequest, Option<ResponseSink<TransactionResponse>>)>,
    is_open: Arc<AtomicCell<bool>>,
    error: Arc<RwLock<Option<Error>>>,
    on_close_register_sink: UnboundedSender<(Box<dyn FnOnce(Option<Error>) + Send + Sync>, UnboundedSender<()>)>,
    shutdown_sink: UnboundedSender<()>,
    // runtime is alive as long as the transaction transmitter is alive:
    background_runtime: Arc<BackgroundRuntime>,
}

impl Drop for TransactionTransmitter {
    fn drop(&mut self) {
        self.submit_close();
    }
}

impl TransactionTransmitter {
    pub(in crate::connection) fn new(
        background_runtime: Arc<BackgroundRuntime>,
        request_sink: UnboundedSender<transaction::Client>,
        response_source: Streaming<transaction::Server>,
    ) -> Self {
        let callback_handler_sink = background_runtime.callback_handler_sink();
        let (buffer_sink, buffer_source) = unbounded_async();
        let (on_close_register_sink, on_close_register_source) = unbounded_async();
        let (shutdown_sink, shutdown_source) = unbounded_async();
        let is_open = Arc::new(AtomicCell::new(true));
        let error = Arc::new(RwLock::new(None));

        background_runtime.spawn(Self::start_workers(
            buffer_source,
            request_sink,
            response_source,
            is_open.clone(),
            error.clone(),
            on_close_register_source,
            callback_handler_sink,
            shutdown_sink.clone(),
            shutdown_source,
        ));
        Self { request_sink: buffer_sink, is_open, error, on_close_register_sink, shutdown_sink, background_runtime }
    }

    pub(in crate::connection) fn is_open(&self) -> bool {
        self.is_open.load() && self.background_runtime.is_open()
    }

    pub(in crate::connection) fn shutdown_sink(&self) -> &UnboundedSender<()> {
        &self.shutdown_sink
    }

    #[cfg(not(feature = "sync"))]
    pub(in crate::connection) fn close(&self) -> impl Promise<'_, Result<()>> {
        box_promise(async move {
            if self.background_runtime.is_open() && self.is_open.compare_exchange(true, false).is_ok() {
                let (closed_sink, mut closed_source) = unbounded_async();
                let close_notifier_callback = Box::new(move |_error| {
                    closed_sink.send(()).ok();
                });
                let on_close_submit_promise = self.on_close(close_notifier_callback);
                let _ = resolve!(on_close_submit_promise);
                *self.error.write().unwrap() = Some(ConnectionError::TransactionIsClosed.into());
                self.shutdown_sink.send(()).ok();
                closed_source.recv().await;
                Ok(())
            } else {
                Ok(())
            }
        })
    }

    #[cfg(feature = "sync")]
    pub(in crate::connection) fn close(&self) -> impl Promise<'_, Result<()>> {
        box_promise(move || {
            if self.background_runtime.is_open() && self.is_open.compare_exchange(true, false).is_ok() {
                let (closed_sink, closed_source) = oneshot();
                let close_notifier_callback = Box::new(move |_error| {
                    closed_sink.send(()).ok();
                });
                let _ = resolve!(self.on_close(close_notifier_callback));
                *self.error.write().unwrap() = Some(ConnectionError::TransactionIsClosed.into());
                self.shutdown_sink.send(()).ok();
                closed_source.recv().ok();
                Ok(())
            } else {
                Ok(())
            }
        })
    }

    // fire and forget close - here for symmetry
    // callers should use 'drop()' instead
    fn submit_close(&mut self) {
        if self.is_open.compare_exchange(true, false).is_ok() {
            self.shutdown_sink.send(()).ok();
        }
    }

    #[cfg(not(feature = "sync"))]
    pub(in crate::connection) fn on_close(
        &self,
        callback: impl FnOnce(Option<Error>) + Send + Sync + 'static,
    ) -> impl Promise<'_, Result<()>> {
        box_promise(async move {
            let (sender, mut sink) = unbounded_async();
            self.on_close_register_sink.send((Box::new(callback), sender)).ok();
            let _ = sink.recv().await;
            Ok(())
        })
    }

    #[cfg(feature = "sync")]
    pub(in crate::connection) fn on_close(
        &self,
        callback: impl FnOnce(Option<Error>) + Send + Sync + 'static,
    ) -> impl Promise<'_, Result<()>> {
        box_promise(move || {
            let (sender, mut sink) = unbounded_async();
            self.on_close_register_sink.send((Box::new(callback), sender)).ok();
            let _ = sink.blocking_recv();
            Ok(())
        })
    }

    #[cfg(not(feature = "sync"))]
    pub(in crate::connection) fn single(
        &self,
        req: TransactionRequest,
    ) -> impl Promise<'static, Result<TransactionResponse>> + use<> {
        if !self.is_open() {
            let error = self.error();
            return box_promise(async move { Err(error) });
        }
        let (res_sink, recv) = oneshot();
        let send_result = self.request_sink.send((req, Some(ResponseSink::AsyncOneShot(res_sink))));
        box_promise(async move {
            send_result.map_err(|_| ConnectionError::TransactionIsClosed)?;
            recv.await?
        })
    }

    #[cfg(feature = "sync")]
    pub(in crate::connection) fn single(
        &self,
        req: TransactionRequest,
    ) -> impl Promise<'static, Result<TransactionResponse>> + use<> {
        if !self.is_open() {
            let error = self.error();
            return box_promise(|| Err(error));
        }
        let (res_sink, recv) = oneshot();
        let send_result = self.request_sink.send((req, Some(ResponseSink::BlockingOneShot(res_sink))));
        box_promise(move || {
            send_result.map_err(|_| ConnectionError::TransactionIsClosed.into()).and_then(|_| recv.recv()?)
        })
    }

    pub(in crate::connection) fn stream(
        &self,
        req: TransactionRequest,
    ) -> Result<impl Stream<Item = Result<TransactionResponse>> + use<>> {
        if !self.is_open() {
            return Err(self.error());
        }
        let (res_part_sink, recv) = unbounded_async();
        self.request_sink
            .send((req, Some(ResponseSink::Streamed(res_part_sink))))
            .map_err(|_| ConnectionError::TransactionIsClosed)?;
        Ok(TransactionResponseStream {
            response_source: recv,
            request_sink: self.request_sink.clone(),
            error: self.error.clone(),
            background_runtime: Arc::downgrade(&self.background_runtime),
            is_finished: false,
        })
    }

    fn error(&self) -> Error {
        closed_error(&self.error, Some(&self.background_runtime))
    }

    async fn start_workers(
        queue_source: UnboundedReceiver<(TransactionRequest, Option<ResponseSink<TransactionResponse>>)>,
        request_sink: UnboundedSender<transaction::Client>,
        response_source: Streaming<transaction::Server>,
        is_open: Arc<AtomicCell<bool>>,
        error: Arc<RwLock<Option<Error>>>,
        on_close_callback_source: UnboundedReceiver<(
            Box<dyn FnOnce(Option<Error>) + Send + Sync>,
            UnboundedSender<()>,
        )>,
        callback_handler_sink: Sender<(Callback, AsyncOneshotSender<()>)>,
        shutdown_sink: UnboundedSender<()>,
        shutdown_signal: UnboundedReceiver<()>,
    ) {
        let collector = ResponseCollector {
            callbacks: Default::default(),
            is_open,
            error,
            on_close: Default::default(),
            callback_handler_sink,
        };
        task::spawn_blocking({
            let collector = collector.clone();
            move || Self::sync_dispatch_loop(queue_source, request_sink, collector, shutdown_signal)
        });
        tokio::spawn(Self::async_listen_loop(response_source, collector, on_close_callback_source, shutdown_sink));
    }

    const DISPATCH_INTERVAL: Duration = Duration::from_micros(50);

    fn sync_dispatch_loop(
        mut request_source: UnboundedReceiver<(TransactionRequest, Option<ResponseSink<TransactionResponse>>)>,
        request_sink: UnboundedSender<transaction::Client>,
        mut collector: ResponseCollector,
        mut shutdown_signal: UnboundedReceiver<()>,
    ) {
        const MAX_GRPC_MESSAGE_LEN: usize = 1_000_000;

        let mut request_buffer = TransactionRequestBuffer::default();
        loop {
            if shutdown_signal.try_recv().is_ok() {
                if !request_buffer.is_empty() {
                    request_sink.send(request_buffer.take()).ok();
                }
                break;
            }
            // sleep, then take all messages off the request queue and dispatch them
            sleep(Self::DISPATCH_INTERVAL);
            while let Ok(recv) = request_source.try_recv() {
                let (request, callback) = recv;
                let request = request.into_proto();
                if let Some(callback) = callback {
                    collector.register(request.req_id.clone().into(), callback);
                }
                if request_buffer.len() + request.encoded_len() > MAX_GRPC_MESSAGE_LEN {
                    request_sink.send(request_buffer.take()).ok();
                }
                request_buffer.push(request);
            }
            if !request_buffer.is_empty() {
                request_sink.send(request_buffer.take()).ok();
            }
        }
    }

    async fn async_listen_loop(
        mut grpc_source: Streaming<transaction::Server>,
        collector: ResponseCollector,
        mut on_close_callback_source: UnboundedReceiver<(
            Box<dyn FnOnce(Option<Error>) + Send + Sync>,
            UnboundedSender<()>,
        )>,
        shutdown_sink: UnboundedSender<()>,
    ) {
        loop {
            let _result = tokio::select! { biased;
                message = grpc_source.next() => {
                    match message {
                        Some(Ok(message)) => collector.collect(message).await,
                        Some(Err(status)) => break collector.close_with_error(status.into()).await,
                        None => break collector.close().await
                    }
                }
                callback_option = on_close_callback_source.recv() => {
                    if let Some((callback, recorded_signal)) = callback_option {
                        collector.on_close.write().unwrap().push(callback);
                        // Best-effort: the registrant may have stopped waiting (e.g. a cancelled close()).
                        recorded_signal.send(()).ok();
                    }
                }
            };
        }
        shutdown_sink.send(()).ok();
    }
}

fn closed_error(error: &RwLock<Option<Error>>, background_runtime: Option<&BackgroundRuntime>) -> Error {
    if let Some(err) = error.read().unwrap().as_ref() {
        return err.clone();
    }
    if background_runtime.is_some_and(BackgroundRuntime::is_open) {
        debug!("Transaction is closed with no message.");
        ConnectionError::TransactionIsClosed.into()
    } else {
        ConnectionError::ServerConnectionIsClosed.into()
    }
}

struct TransactionResponseStream {
    response_source: UnboundedReceiver<StreamResponse<TransactionResponse>>,
    request_sink: UnboundedSender<(TransactionRequest, Option<ResponseSink<TransactionResponse>>)>,
    error: Arc<RwLock<Option<Error>>>,
    background_runtime: Weak<BackgroundRuntime>,
    is_finished: bool,
}

impl TransactionResponseStream {
    // Returns the next item of the stream, if the response produces one
    fn process_response(
        &mut self,
        response: Option<StreamResponse<TransactionResponse>>,
    ) -> Option<Result<TransactionResponse>> {
        match response {
            Some(StreamResponse::Result(result)) => {
                self.is_finished = result.is_err();
                Some(result)
            }
            Some(StreamResponse::Continue(request_id)) => {
                match self.request_sink.send((TransactionRequest::Stream { request_id }, None)) {
                    Ok(_) => None,
                    Err(_) => Some(Err(self.interrupt())),
                }
            }
            Some(StreamResponse::Done) => {
                self.is_finished = true;
                None
            }
            None => Some(Err(self.interrupt())),
        }
    }

    fn interrupt(&mut self) -> Error {
        self.is_finished = true;
        closed_error(&self.error, self.background_runtime.upgrade().as_deref())
    }
}

#[cfg(feature = "sync")]
impl Iterator for TransactionResponseStream {
    type Item = Result<TransactionResponse>;

    fn next(&mut self) -> Option<Self::Item> {
        while !self.is_finished {
            let response = self.response_source.blocking_recv();
            if let Some(result) = self.process_response(response) {
                return Some(result);
            }
        }
        None
    }
}

#[cfg(not(feature = "sync"))]
impl Stream for TransactionResponseStream {
    type Item = Result<TransactionResponse>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        while !this.is_finished {
            let response = ready!(this.response_source.poll_recv(cx));
            if let Some(result) = this.process_response(response) {
                return Poll::Ready(Some(result));
            }
        }
        Poll::Ready(None)
    }
}

#[derive(Default)]
struct TransactionRequestBuffer {
    reqs: Vec<transaction::Req>,
    len: usize,
}

impl TransactionRequestBuffer {
    fn is_empty(&self) -> bool {
        self.reqs.is_empty()
    }

    fn len(&self) -> usize {
        self.len
    }

    fn push(&mut self, request: transaction::Req) {
        self.len += request.encoded_len();
        self.reqs.push(request);
    }

    fn take(&mut self) -> transaction::Client {
        self.len = 0;
        transaction::Client { reqs: std::mem::take(&mut self.reqs) }
    }
}

#[derive(Clone)]
struct ResponseCollector {
    callbacks: Arc<RwLock<HashMap<RequestID, ResponseSink<TransactionResponse>>>>,
    is_open: Arc<AtomicCell<bool>>,
    error: Arc<RwLock<Option<Error>>>,
    on_close: Arc<RwLock<Vec<Box<dyn FnOnce(Option<Error>) + Send + Sync>>>>,
    callback_handler_sink: Sender<(Callback, AsyncOneshotSender<()>)>,
}

impl ResponseCollector {
    fn register(&mut self, request_id: RequestID, callback: ResponseSink<TransactionResponse>) {
        self.callbacks.write().unwrap().insert(request_id, callback);
    }

    fn remove(&self, request_id: &RequestID) -> Option<ResponseSink<TransactionResponse>> {
        self.callbacks.write().unwrap().remove(request_id)
    }

    fn fail(&self, request_id: &RequestID, error: ConnectionError) {
        error!("{error}");
        if let Some(sink) = self.remove(request_id) {
            sink.error(error);
        }
    }

    async fn collect(&self, message: transaction::Server) {
        match message.server {
            Some(Server::Res(res)) => self.collect_res(res),
            Some(Server::ResPart(res_part)) => self.collect_res_part(res_part).await,
            None => error!("{}", ConnectionError::MissingResponseField { field: "server" }),
        }
    }

    fn collect_res(&self, res: transaction::Res) {
        let request_id = res.req_id.clone().into();
        if !self.callbacks.read().unwrap().contains_key(&request_id) {
            error!("{}", ConnectionError::UnknownRequestId { request_id });
            return;
        }

        let ok_response = match TransactionResponse::try_from_proto(res) {
            Ok(response) => response,
            Err(err) => {
                let sink = self.callbacks.write().unwrap().remove(&request_id).unwrap();
                sink.error(err);
                return;
            }
        };

        if matches!(&ok_response, TransactionResponse::Query(_)) {
            let guard = self.callbacks.write().unwrap();
            let sink = guard.get(&request_id).unwrap();
            sink.send_result(Ok(ok_response));
        } else {
            let sink = self.callbacks.write().unwrap().remove(&request_id).unwrap();
            sink.finish(Ok(ok_response));
        }
    }

    async fn collect_res_part(&self, res_part: transaction::ResPart) {
        let request_id = res_part.req_id.clone().into();

        match res_part.res_part {
            Some(ResPart::QueryRes(query_res)) => match TransactionResponse::try_from_proto(query_res) {
                Ok(response) => match self.callbacks.read().unwrap().get(&request_id) {
                    Some(sink) => sink.send_result(Ok(response)),
                    None => error!("{}", ConnectionError::UnknownRequestId { request_id }),
                },
                Err(err) => {
                    error!("{}", err);
                    match self.remove(&request_id) {
                        Some(sink) => sink.error(err),
                        None => error!("{}", ConnectionError::UnknownRequestId { request_id }),
                    }
                }
            },
            Some(ResPart::StreamRes(stream_res)) => match stream_res.state {
                None => self.fail(
                    &request_id,
                    ConnectionError::MissingResponseField { field: "transaction.res_part.res_part.stream_res.state" },
                ),
                Some(state) => match state {
                    State::Continue(_) => match self.callbacks.read().unwrap().get(&request_id) {
                        Some(sink) => sink.send_continuable(request_id),
                        None => error!("{}", ConnectionError::UnknownRequestId { request_id: request_id.clone() }),
                    },
                    State::Done(_) => {
                        if let Some(sink) = self.remove(&request_id) {
                            sink.finish_stream();
                        }
                    }
                    State::Error(error) => match self.remove(&request_id) {
                        Some(sink) => sink.finish(Ok(TransactionResponse::Query(QueryResponse::from_proto(error)))),
                        None => error!("{}", ConnectionError::UnknownRequestId { request_id }),
                    },
                },
            },
            None => {
                self.fail(&request_id, ConnectionError::MissingResponseField { field: "transaction.res_part.res_part" })
            }
        }
    }

    async fn close(self) {
        self.is_open.store(false);
        let mut listeners = std::mem::take(&mut *self.callbacks.write().unwrap());
        for (_, listener) in listeners.drain() {
            listener.finish(Ok(TransactionResponse::Close));
        }
        let on_close_callbacks = std::mem::take(&mut *self.on_close.write().unwrap());
        for callback in on_close_callbacks {
            let (response_sink, response) = oneshot_async();
            self.callback_handler_sink.send((Box::new(move || callback(None)), response_sink)).unwrap();
            response.await.ok();
        }
    }

    async fn close_with_error(self, error: Error) {
        self.is_open.store(false);
        *self.error.write().unwrap() = Some(error.clone());
        let mut listeners = std::mem::take(&mut *self.callbacks.write().unwrap());
        for (_, listener) in listeners.drain() {
            listener.error(error.clone());
        }
        let callbacks = std::mem::take(&mut *self.on_close.write().unwrap());
        for callback in callbacks {
            let error = error.clone();
            let (response_sink, response) = oneshot_async();
            self.callback_handler_sink.send((Box::new(move || callback(Some(error))), response_sink)).unwrap();
            response.await.ok();
        }
    }
}
