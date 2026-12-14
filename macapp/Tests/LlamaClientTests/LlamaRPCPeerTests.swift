import XCTest
import LlamaClient

final class LlamaRPCPeerTests: XCTestCase {
    func testExplicitPrivateEndpoints() {
        for endpoint in ["169.254.2.1:50052", "10.1.2.3:1", "192.168.2.3:65535", "172.31.1.2:80", "127.0.0.1:50052"] {
            XCTAssertEqual(LlamaRPCPeer(" \(endpoint) ")?.endpoint, endpoint)
        }
    }

    func testRejectPublicAmbiguousAndMalformedEndpoints() {
        for endpoint in ["", "0.0.0.0:50052", "8.8.8.8:80", "172.32.1.2:80", "172.15.0.2:80", "host:50052",
                         "10.1.2.3", "10.1.2.3:65536", "10.1.2.3:0", "10.1.2.3:1:2", "010.1.2.3:80",
                         "10..1.2.3:80", "10.1.2.3:80,10.1.2.4:80", "10.1.2.3:+80"] {
            XCTAssertNil(LlamaRPCPeer(endpoint), endpoint)
        }
    }
}
