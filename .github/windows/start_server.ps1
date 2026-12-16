# Licensed to the Apache Software Foundation (ASF) under one
# or more contributor license agreements.  See the NOTICE file
# distributed with this work for additional information
# regarding copyright ownership.  The ASF licenses this file
# to you under the Apache License, Version 2.0 (the
# "License"); you may not use this file except in compliance
# with the License.  You may obtain a copy of the License at
#
#   http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing,
# software distributed under the License is distributed on an
# "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
# KIND, either express or implied.  See the License for the
# specific language governing permissions and limitations
# under the License.

# Windows runners stop a step's processes when it ends, so each step that needs the server starts it
$server = Get-ChildItem "$env:GITHUB_WORKSPACE\typedb-server" -Recurse -Filter typedb_server_bin.exe
Start-Process -FilePath $server.FullName `
    -ArgumentList '--development-mode.enabled=true', '--server.http.enabled=false' `
    -RedirectStandardOutput "$env:GITHUB_WORKSPACE\typedb-server.out.log" `
    -RedirectStandardError "$env:GITHUB_WORKSPACE\typedb-server.err.log"
foreach ($i in 1..60) {
    try { (New-Object Net.Sockets.TcpClient('127.0.0.1', 1729)).Close(); return } catch { Start-Sleep -Seconds 1 }
}
throw "TypeDB server did not start listening on port 1729"
