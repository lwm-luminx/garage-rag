import SwiftUI

/// A run's log folded under one line ("Embedding Output  25 lines"), the way the MCP Server and Database pages
/// keep their servers' output: the page leads with what the person can do, and the log is one click away.
/// Whether it is open is remembered under `storageKey`.
struct OutputDisclosure<Content: View>: View {
    let title: String
    let lineCount: Int
    let accessibilityIdentifier: String
    @AppStorage private var isExpanded: Bool
    @ViewBuilder let content: () -> Content

    init(
        _ title: String,
        lineCount: Int,
        storageKey: String,
        accessibilityIdentifier: String,
        @ViewBuilder content: @escaping () -> Content
    ) {
        self.title = title
        self.lineCount = lineCount
        self.accessibilityIdentifier = accessibilityIdentifier
        self._isExpanded = AppStorage(wrappedValue: false, storageKey)
        self.content = content
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button {
                withAnimation(.easeInOut(duration: 0.2)) { isExpanded.toggle() }
            } label: {
                HStack(spacing: 6) {
                    DisclosureChevron(isExpanded: isExpanded)
                    Text(title)
                    Text("\(lineCount.formatted()) \(lineCount == 1 ? "line" : "lines")")
                        .foregroundStyle(.secondary)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier(accessibilityIdentifier)

            if isExpanded {
                content()
            }
        }
    }
}
