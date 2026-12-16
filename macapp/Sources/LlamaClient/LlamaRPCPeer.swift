import Foundation

/// An operator-entered llama.cpp worker. No DNS, discovery or persisted destinations.
public struct LlamaRPCPeer: Sendable {
    public let endpoint: String

    public init?(_ text: String) {
        let parts = text.trimmingCharacters(in: .whitespacesAndNewlines)
            .split(separator: ":", omittingEmptySubsequences: false)
        guard parts.count == 2, let port = UInt16(parts[1]), port > 0,
              String(port) == parts[1] else { return nil }
        let octets = parts[0].split(separator: ".", omittingEmptySubsequences: false).compactMap { UInt8($0) }
        guard octets.count == 4, octets.map(String.init).joined(separator: ".") == parts[0] else { return nil }
        let a = octets[0], b = octets[1]
        guard a == 10 || a == 127 || (a == 172 && (16...31).contains(b))
              || (a == 192 && b == 168) || (a == 169 && b == 254) else { return nil }
        endpoint = "\(parts[0]):\(port)"
    }
}
