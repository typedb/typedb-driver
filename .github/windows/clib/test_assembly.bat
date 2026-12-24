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

REM needs to be called such that software installed
REM by Chocolatey in prepare.bat is accessible
choco install 7zip.portable --limit-output --yes --no-progress || exit /b
choco install cmake.install --version 3.27.0 --installargs '"ADD_CMAKE_TO_PATH=User"' --limit-output --yes --no-progress || exit /b
CALL refreshenv

CALL bazel --output_base=C:\b build --config=ci @typedb_artifact_windows-x86_64//file || exit /b
powershell -Command "Copy-Item -Path (Get-ChildItem -Path bazel-typedb-driver\external\*typedb_artifact_windows-x86_64\file\typedb-all-windows*) -Destination typedb-all-windows.zip" || exit /b
7z x typedb-all-windows.zip || exit /b
powershell -Command "Move-Item -Path typedb-all-windows-* -Destination typedb-all-windows" || exit /b

CALL bazel --output_base=C:\b build --config=ci //c:assemble-windows-x86_64-zip || exit /b
mkdir test_assembly_clib
pushd test_assembly_clib || exit /b
7z x ..\bazel-bin\c\typedb-driver-clib-windows-x86_64.zip || exit /b
cmake ..\c\tests\assembly -DTYPEDB_ASSEMBLY=%cd%\typedb-driver-clib-windows-x86_64  || exit /b
cmake --build . --config release || exit /b
popd
set PATH=%cd%\test_assembly_clib\typedb-driver-clib-windows-x86_64\lib;%PATH%;

START /B "" typedb-all-windows\typedb server --development-mode.enabled=true --server.http.enabled=false
powershell -Command "Start-Sleep -Seconds 10"

test_assembly_clib\Release\test_assembly.exe
SET IS_ERROR=%ERRORLEVEL%

REM kill typedb server
wmic process where "commandline like '%%typedb%%'" delete

EXIT %IS_ERROR%
