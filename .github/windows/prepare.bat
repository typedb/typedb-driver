@echo off
REM Licensed to the Apache Software Foundation (ASF) under one
REM or more contributor license agreements.  See the NOTICE file
REM distributed with this work for additional information
REM regarding copyright ownership.  The ASF licenses this file
REM to you under the Apache License, Version 2.0 (the
REM "License"); you may not use this file except in compliance
REM with the License.  You may obtain a copy of the License at
REM
REM   http://www.apache.org/licenses/LICENSE-2.0
REM
REM Unless required by applicable law or agreed to in writing,
REM software distributed under the License is distributed on an
REM "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
REM KIND, either express or implied.  See the License for the
REM specific language governing permissions and limitations
REM under the License.

REM Remove long path restriction from windows, though specific programs may still have it.
reg add "HKLM\SYSTEM\CurrentControlSet\Control\FileSystem" /v LongPathsEnabled /t REG_DWORD /d 1 /f
call refreshenv

REM shorten the workspace name so that we can avoid the long path restriction
git apply .github\windows\git.patch || exit /b

IF /I "%PROCESSOR_ARCHITECTURE%"=="ARM64" (
    REM Bazel 8.9.0 embeds a JDK with the fix for Windows ARM64 hangs ^(bazelbuild/bazel#28520^)
    ECHO USE_BAZEL_VERSION=8.9.0>>"%GITHUB_ENV%"
    REM Without CARGO_BAZEL_GENERATOR_URL, rules_rust builds a native cargo-bazel: Bazel can't delete the emulated x64 one after running it
    REM dependencies.config's x64 JDK would replace the image's native one for the Java tests
) ELSE (
    ECHO CARGO_BAZEL_GENERATOR_URL=https://repo.typedb.com/public/public-tools/raw/versions/0.0.0/cargo-bazel-win-x86_64>>"%GITHUB_ENV%"

    REM install dependencies needed for build
    choco install .github\windows\dependencies.config  --limit-output --yes --no-progress || exit /b
)

REM permanently set variables for Bazel build
SETX BAZEL_SH "C:\Program Files\Git\usr\bin\bash.exe"
