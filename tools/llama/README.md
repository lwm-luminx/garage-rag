# Garage 2.5 preview · llama.cpp RPC

In **Models → Inference → Distributed Inference**, choose a downloaded GGUF,
enter the worker's IPv4 address and port, type a prompt and select **Run on
Worker**. Garage sends a single request to its bundled llama.cpp engine. The
engine loads a separate model for that run with the worker's devices and local
Metal, generates up to 128 tokens, then releases that model. Loading another
copy needs extra memory. No worker is saved or added to the default device list.

Use **only a trusted, isolated network and non-sensitive data**. The
[upstream RPC documentation](https://github.com/ggml-org/llama.cpp/blob/v1.1.1/tools/rpc/README.md)
describes the security limitations. The worker can receive weights and
prompt-derived data. This feature does not search the Garage index or attach
chat history. Normal inference, embeddings and distillation do not use the worker.

## Prepare the other Mac

Build the matching upstream worker with Xcode and CMake. Replace the example
address with that Mac's address on the isolated link. Restrict access to
the participating computers.

```sh
git clone --branch v1.1.1 --depth 1 https://github.com/ggml-org/llama.cpp.git
cd llama.cpp
cmake -S . -B build -DGGML_RPC=ON -DCMAKE_BUILD_TYPE=Release
cmake --build build --target ggml-rpc-server --parallel 4
build/bin/ggml-rpc-server --host 10.0.0.2 --port 50052
```

Use `10.0.0.2:50052` in Garage for this example. Grant local network access
when macOS asks. For a TCP-only worker, start it with `GGML_RPC_NO_RDMA=1`.
Garage accepts private, link-local and loopback IPv4 addresses.

## Thunderbolt

Follow [Apple TN3205](https://developer.apple.com/documentation/technotes/tn3205-low-latency-communication-with-rdma-over-thunderbolt)
on both machines. RDMA requires Apple silicon, Thunderbolt 5 and macOS 26.2
or later. Enable it in Recovery with `rdma_ctl enable`, reboot, and check
`rdma_ctl status` and `ibv_devices`. Enter the peer's Thunderbolt address.
llama.cpp starts with TCP and negotiates RDMA when available. Use the worker's
per-connection log to verify the transport. The startup banner indicates only
what the build supports.

The Mac app requests local network access and the sandboxed inference helper
has the outgoing network entitlement. The build weak-links librdma using a
macOS 26.2 or later SDK. TN3205 lists no separate public RDMA entitlement.
Direct Thunderbolt operation in the App Sandbox still needs hardware testing.

## Upstream credits

The [ggml authors](https://github.com/ggml-org/llama.cpp/blob/v1.1.1/LICENSE)
provide the implementation under the MIT license. Garage supplies the controls
and passes the selected devices to llama.cpp. Thanks to
[Radoslav Gerganov for the RPC backend](https://github.com/ggml-org/llama.cpp/pull/6829),
[Valeriy Dubov for native RDMA](https://github.com/ggml-org/llama.cpp/pull/20590),
[Ryan Churaman for Apple RDMA](https://github.com/ggml-org/llama.cpp/pull/26421),
[EAddario for static linking](https://github.com/ggml-org/llama.cpp/pull/28492),
[Aman Gupta for completion handling](https://github.com/ggml-org/llama.cpp/pull/29440)
and the other llama.cpp contributors.
