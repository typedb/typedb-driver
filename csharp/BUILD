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

load("@rules_dotnet//dotnet:defs.bzl", "csharp_binary", "csharp_library")
load("@typedb_bazel_distribution//docs/doxygen:rules.bzl", "doxygen_docs")
load("@typedb_bazel_distribution//nuget:rules.bzl", "nuget_pack", "nuget_push")
load("@typedb_dependencies//distribution:deployment.bzl", "deployment")
load("@typedb_dependencies//tool/checkstyle:rules.bzl", "checkstyle_test")
load(":build_opts.bzl", "target_framework", "target_frameworks", "targeting_packs", "nullable_context")
load(":rules.bzl", "swig_native_csharp_library", "swig_native_nuget_pack")
load("//csharp:docs_structure.bzl", "dir_mapping")
load("//tool/docs:csharp/rules.bzl", "doxygen_csharp_to_adoc")
load("//tool/docs:examples/rules.bzl", "test_to_example", "update_markdown_example")

load(":custom_transition.bzl", "clib_wrapper_force_config")

clib_wrapper_force_config(
    name = "typedb_driver_clib_headers_for_csharp",
    actual = "//c:typedb_driver_clib_headers"
)

swig_native_csharp_library(
    name = "typedb_driver_pinvoke",
    native_lib_name = "typedb_driver",
    lib = ":typedb_driver_clib_headers_for_csharp",
    namespace = "TypeDB.Driver.Pinvoke",
    interface = "//c:typedb_driver.i",
    includes = ["//c:swig/typedb_driver_csharp.swg"],
    enable_cxx = True,
    nullable_context = nullable_context,
    target_frameworks = target_frameworks,
    targeting_packs = targeting_packs,
    visibility = ["//visibility:public"],
)

csharp_library(
    name = "driver-csharp",
    srcs = glob(["*.cs"]),
    resources = ["//:LICENSE"],
    deps = [
        "//csharp/Api:api",
        "//csharp/Common:common",
        "//csharp/Connection:connection",
        "//csharp/Concept:concept",
        "//csharp:typedb_driver_pinvoke",
    ],
    out = "TypeDB.Driver",
    target_frameworks = target_frameworks,
    targeting_packs = targeting_packs,
    visibility = ["//visibility:public"],
)

swig_native_nuget_pack(
    name = "driver-csharp-runtime-pack",
    id = "TypeDB.Driver.Pinvoke",
    libs = {
        ":typedb_driver_pinvoke": "TypeDB.Driver.Pinvoke",
    },
    native_libs = ["typedb_driver"],
    files = {
        "README.md": "README.md",
    },
    target_framework = target_framework,
    nuspec_template = "TypeDB.Driver.Pinvoke.nuspec",
    visibility= ["//visibility:public"],
    platforms = {
        "@typedb_bazel_distribution//platform:is_mac_arm64": "osx-arm64",
        "@typedb_bazel_distribution//platform:is_mac_x86_64": "osx-x64",
        "@typedb_bazel_distribution//platform:is_linux_arm64": "linux-arm64",
        "@typedb_bazel_distribution//platform:is_linux_x86_64": "linux-x64",
        "@typedb_bazel_distribution//platform:is_windows_x86_64": "win-x64",
        "@typedb_bazel_distribution//platform:is_windows_arm64": "win-arm64",
    },
)

nuget_push(
    name = "driver-csharp-runtime-push",
    src = ":driver-csharp-runtime-pack",
    snapshot_url = deployment['nuget']['snapshot'],
    release_url = deployment['nuget']['release'],
)

nuget_pack(
    name = "driver-csharp-pack",
    id = "TypeDB.Driver",
    libs = {
        ":driver-csharp": "TypeDB.Driver",
        "//csharp/Analyze:analyze": "TypeDB.Driver.Analyze",
        "//csharp/Answer:answer": "TypeDB.Driver.Answer",
        "//csharp/Api:api": "TypeDB.Driver.Api",
        "//csharp/Common:common": "TypeDB.Driver.Common",
        "//csharp/Connection:connection": "TypeDB.Driver.Connection",
        "//csharp/Concept:concept": "TypeDB.Driver.Concept",
        "//csharp/User:user": "TypeDB.Driver.User",
    },
    files = {
        "README.md": "README.md",
    },
    target_framework = target_framework,
    nuspec_template = "TypeDB.Driver.nuspec",
    visibility = ["//visibility:public"],
)

nuget_push(
    name = "driver-csharp-push",
    src = ":driver-csharp-pack",
    snapshot_url = deployment['nuget']['snapshot'],
    release_url = deployment['nuget']['release'],
)

filegroup(
    name = "docs_source_files",
    srcs = [":TypeDB.cs"],
)

# TODO: Not hermetic - requires doxygen on the host (https://github.com/typedb/bazel-distribution/issues/412)
doxygen_docs(
    name = "docs_html",
    project_name = "TypeDB C# Driver",
    sources = [
        ":docs_source_files",
        "//csharp/Api:docs_source_files",
        "//csharp/Common:docs_source_files"
    ],
    main_page_md = ":README.md",
    tags = ["manual"],
)

doxygen_csharp_to_adoc(
    name = "docs_adoc",
    data = [":docs_html"],
    docs_dirs = dir_mapping,
    output_dir = 'docs/modules/ROOT/partials/csharp',
    tags = ["manual"]
)

test_to_example(
    name = "example",
    input = "//csharp/Test/Integration:ExampleTest.cs",
    output = "csharp/TypeDBExample.cs",
    removed_lines = ["Assert", "Fail(", "NUnit", "[TestFixture]", "[SetUp]"],
    changed_words = {
        "TypeDB.Driver.Test.Integration": "TypeDB.Driver.Examples",
        "ExampleTest": "TypeDBExample",
    },
    header_comment_sign = "//",
)

update_markdown_example(
    name = "readme_example",
    input = "TypeDBExample.cs",
    output = ":README.md",
    start_marker = "EXAMPLE_START_MARKER",
    end_marker = "EXAMPLE_END_MARKER",
    language_tag = "csharp",
    removed_header = "//",
)

checkstyle_test(
    name = "checkstyle",
    size = "small",
    include = glob(["*"]),
    exclude = glob([
        "README.md",
        "docs/**/*.adoc",
        "TypeDBExample.cs",
    ]),
    license_type = "apache-header",
)
