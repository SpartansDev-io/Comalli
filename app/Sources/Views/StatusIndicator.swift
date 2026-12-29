import SwiftUI

/// Usa formas distintas además del color, para que el estado se distinga sin
/// depender de él.
struct StatusIndicator: View {
    let status: ConnectionStatus

    var body: some View {
        Group {
            if status == .connecting {
                ProgressView().controlSize(.mini)
            } else {
                Image(systemName: symbolName).foregroundStyle(color)
            }
        }
        .help(status.label)
        .accessibilityLabel(status.label)
    }

    private var symbolName: String {
        switch status {
        case .inactive, .connecting: "circle"
        case .connected: "circle.fill"
        case .failed: "exclamationmark.triangle.fill"
        }
    }

    private var color: Color {
        switch status {
        case .inactive, .connecting: .secondary
        case .connected: .green
        case .failed: .orange
        }
    }
}
