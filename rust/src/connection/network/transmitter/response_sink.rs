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

use std::fmt::Debug;

use crossbeam::channel::Sender as SyncOneshotSender;
use tokio::sync::mpsc::UnboundedSender;
#[cfg(not(feature = "sync"))]
use tokio::sync::oneshot::Sender as AsyncOneshotSender;
use tracing::{debug, error};

use crate::{
    Error,
    common::{RequestID, Result},
    error::InternalError,
};

#[derive(Debug)]
pub(super) enum ResponseSink<T> {
    #[cfg(not(feature = "sync"))]
    AsyncOneShot(AsyncOneshotSender<Result<T>>),
    BlockingOneShot(SyncOneshotSender<Result<T>>),
    Streamed(UnboundedSender<StreamResponse<T>>),
}

pub(super) enum StreamResponse<T> {
    Result(Result<T>),
    Continue(RequestID),
    // A stream whose channel closes without this marker has been interrupted
    Done,
}

impl<T: Debug> ResponseSink<T> {
    pub(super) fn finish(self, response: Result<T>) {
        let result = match self {
            #[cfg(not(feature = "sync"))]
            Self::AsyncOneShot(sink) => sink.send(response).map_err(|_| InternalError::SendError.into()),
            Self::BlockingOneShot(sink) => sink.send(response).map_err(Error::from),
            Self::Streamed(sink) => sink
                .send(StreamResponse::Result(response))
                .and_then(|()| sink.send(StreamResponse::Done))
                .map_err(Error::from),
        };
        match result {
            Err(Error::Internal(err @ InternalError::SendError)) => debug!("ResponseSink::finish - {err}"),
            Err(err) => error!("{err}"),
            Ok(()) => (),
        }
    }

    pub(super) fn send_result(&self, response: Result<T>) {
        let result = match self {
            Self::Streamed(sink) => sink.send(StreamResponse::Result(response)).map_err(Error::from),
            _ => unreachable!("attempted to stream over a one-shot callback"),
        };
        match result {
            Err(Error::Internal(err @ InternalError::SendError)) => debug!("ResponseSink::send_result - {err}"),
            Err(err) => error!("{err}"),
            Ok(()) => (),
        }
    }

    pub(super) fn send_continuable(&self, request_id: RequestID) {
        let result = match self {
            Self::Streamed(sink) => sink.send(StreamResponse::Continue(request_id)).map_err(Error::from),
            _ => unreachable!("attempted to stream over a one-shot callback"),
        };
        match result {
            Err(Error::Internal(err @ InternalError::SendError)) => {
                debug!("ResponseSink::send_continuable - {err}")
            }
            Err(err) => error!("{err}"),
            Ok(()) => (),
        }
    }

    pub(super) fn finish_stream(self) {
        let result = match self {
            Self::Streamed(sink) => sink.send(StreamResponse::Done).map_err(Error::from),
            _ => unreachable!("attempted to stream over a one-shot callback"),
        };
        match result {
            Err(Error::Internal(err @ InternalError::SendError)) => debug!("ResponseSink::finish_stream - {err}"),
            Err(err) => error!("{err}"),
            Ok(()) => (),
        }
    }

    pub(super) fn error(self, error: impl Into<Error>) {
        match self {
            #[cfg(not(feature = "sync"))]
            Self::AsyncOneShot(sink) => sink.send(Err(error.into())).ok(),
            Self::BlockingOneShot(sink) => sink.send(Err(error.into())).ok(),
            Self::Streamed(sink) => sink.send(StreamResponse::Result(Err(error.into()))).ok(),
        };
    }
}
