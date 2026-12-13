Removed zig from the Rust release: Linux targets build with `musl-tools`,
which has no C++ compiler, and aarch64 Linux builds and runs its tests on an
ARM runner.
