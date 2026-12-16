import SwiftUI
import LlamaClient
import ModelDownloadClient

extension ModelsView {
    var distributedSection: some View {
        let models = inferenceModelItems.compactMap { item -> DistributedRun.Model? in
            guard item.provider == .llamaXPC, let file = getDownloadedInfo(item: item),
                  file.path.lowercased().hasSuffix(".gguf") else { return nil }
            return .init(name: item.name, path: file.path)
        }
        return DistributedRun(models: models, client: llama.client)
    }
}

/// One explicit prompt. No conversation history, retrieval, saved worker or change to the default model.
private struct DistributedRun: View {
    struct Model: Identifiable {
        let name: String
        let path: String
        var id: String { path }
    }

    let models: [Model]
    let client: LlamaClient
    @State private var path = ""
    @State private var address = ""
    @State private var prompt = ""
    @State private var running = false
    @State private var output = ""
    @State private var failure: String?

    var body: some View {
        GroupBox {
            DisclosureGroup {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Run one prompt with a trusted llama.cpp worker on an isolated network. Use its Thunderbolt IP for automatic RDMA negotiation. Otherwise llama.cpp uses TCP.")
                    Label("RPC traffic is unauthenticated and unencrypted. The worker receives model and prompt data. Your Garage index stays local.", systemImage: "exclamationmark.triangle")
                        .font(.callout)
                    if models.isEmpty {
                        Text("Download a GGUF inference model above to get started.").foregroundStyle(.secondary)
                    } else {
                        fields
                    }
                    if let failure { Text(failure).foregroundStyle(.red).textSelection(.enabled) }
                    if !output.isEmpty { Text(output).textSelection(.enabled) }
                    Text("RPC by [Radoslav Gerganov](https://github.com/ggml-org/llama.cpp/pull/6829) · RDMA by [Valeriy Dubov](https://github.com/ggml-org/llama.cpp/pull/20590) and [Ryan Churaman](https://github.com/ggml-org/llama.cpp/pull/26421) with the llama.cpp contributors.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 8)
            } label: {
                Label("Distributed Inference · llama.cpp RPC", systemImage: "network")
                    .font(.headline)
            }
            .padding(6)
        }
        .accessibilityIdentifier("models.inference.distributed")
    }

    private var fields: some View {
        let peer = LlamaRPCPeer(address)
        let selected = models.first { $0.path == path }
        return VStack(alignment: .leading, spacing: 8) {
            Picker("Model", selection: $path) {
                Text("Choose a downloaded model").tag("")
                ForEach(models) { model in Text(model.name).tag(model.path) }
            }
            TextField("Worker IPv4 address and port, e.g. 10.0.0.2:50052", text: $address)
                .accessibilityLabel("Worker address and port")
            if !address.isEmpty && peer == nil {
                Text("Enter a private, link-local or loopback IPv4 address and port.").font(.caption)
            }
            TextField("Prompt for this run", text: $prompt, axis: .vertical).lineLimit(2...6)
            HStack {
                Button("Run on Worker") {
                    guard let peer, let selected else { return }
                    running = true
                    failure = nil
                    output = ""
                    Task { @MainActor in
                        defer { running = false }
                        do {
                            let text = try await client.distributedCompletion(path: selected.path, peer: peer, prompt: prompt)
                            output = text.isEmpty ? "The model returned no text." : text
                        } catch {
                            failure = error.localizedDescription
                        }
                    }
                }
                .disabled(peer == nil || selected == nil || prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                if running { ProgressView().controlSize(.small) }
                Text("Up to 128 tokens").font(.caption).foregroundStyle(.secondary)
            }
        }
        .disabled(running)
    }
}
