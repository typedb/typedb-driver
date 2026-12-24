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

load("@typedb_bazel_distribution//pip:rules.bzl", "assemble_pip", "deploy_pip")

load("@typedb_dependencies//builder/swig:python.bzl", "swig_python", "py_native_lib_rename")
load("@typedb_dependencies//distribution:deployment.bzl", "deployment")


_WHEEL_PLATFORM_TAGS = {
    "linux-arm64": "manylinux_2_17_aarch64",
    "linux-x86_64": "manylinux_2_17_x86_64",
    "mac-arm64": "macosx_11_0_arm64",
    "mac-x86_64": "macosx_11_0_x86_64",
    "windows-arm64": "win_arm64",
    "windows-x86_64": "win_amd64",
}

def native_driver_versioned(python_versions):
    for version in python_versions:
        swig_python(
            name = "native_driver_python_wrapper" + version["suffix"],
            shared_lib_name = "native_driver_python" + version["suffix"],
            import_name = "native_driver_python",
            lib = "//c:typedb_driver_clib_headers",
            interface = "//c:typedb_driver.i",
            includes = ["//c:swig/typedb_driver_python.swg"],
            enable_cxx = True,
            python_headers = version["python_headers"],
            libpython = version["libpython"],
            target_compatible_with = _compatible_with(version["platforms"]),
            visibility = ["//visibility:public"]
        )

        native.genrule(
            name = "native-driver-wrapper" + version["suffix"],
            outs = ["typedb/native_driver_wrapper" + version["suffix"] + ".py"],
            srcs = [":native_driver_python_wrapper" + version["suffix"]],
            cmd = "cp $< $@",
            visibility = ["//visibility:public"]
        )

        py_native_lib_rename(
            name = "native-driver-binary" + version["suffix"],
            out = "typedb/native_driver_python" + version["suffix"],
            src = ":native_driver_python" + version["suffix"],
            visibility = ["//visibility:public"]
        )

        native.py_library(
            name = "driver_python" + version["suffix"],
            srcs = native.glob(["typedb/**/*.py"]) + [":native-driver-wrapper" + version["suffix"]],
            data = [":native-driver-binary" + version["suffix"]],
            deps = [":native_driver_python_wrapper" + version["suffix"]],
            imports = ["."],
            visibility = ["//visibility:public"]
        )

        assemble_pip(
            name = "assemble-pip" + version["suffix"],
            target = ":driver_python" + version["suffix"],
            package_name = "typedb-driver",
            suffix = version["suffix"],
            classifiers = [
                "Programming Language :: Python",
                "Programming Language :: Python :: " + version["python_version"],
                "License :: OSI Approved :: Apache Software License",
                "Operating System :: OS Independent",
                "Intended Audience :: Developers",
                "Intended Audience :: Science/Research",
                "Environment :: Console",
                "Topic :: Database :: Front-Ends"
            ],
            url = "https://github.com/typedb/typedb-driver",
            author = "TypeDB Community",
            author_email = "community@typedb.com",
            license = "Apache-2.0",
            requirements_file = "//python:requirements.txt",
            keywords = ["typedb", "database", "graph", "knowledgebase", "knowledge-engineering"],
            description = "TypeDB Driver for Python",
            long_description_file = "//python:README.md",
        )

        # The native extension only works with the CPython version it is built for
        python_abi_tag = "cp{0}-cp{0}".format(version["suffix"])
        deploy_pip(
            name = "deploy-pip" + version["suffix"],
            target = ":assemble-pip" + version["suffix"],
            snapshot = deployment['pypi']['snapshot'],
            release = deployment['pypi']['release'],
            suffix = version["suffix"],
            distribution_tag = select({
                _platform_setting(platform): python_abi_tag + "-" + tag
                for platform, tag in _WHEEL_PLATFORM_TAGS.items()
            }),
        )

def _compatible_with(platforms):
    conditions = {_platform_setting(platform): [] for platform in platforms}
    conditions["//conditions:default"] = ["@platforms//:incompatible"]
    return select(conditions)

def _platform_setting(platform):
    return "@typedb_bazel_distribution//platform:is_" + platform.replace("-", "_")
