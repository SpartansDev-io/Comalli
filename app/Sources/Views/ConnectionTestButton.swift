import SwiftUI

struct ConnectionTestButton: View {
    private enum Outcome {
        case running
        case success(ServerInfo)
        case failure(String)
    }

    let test: () async throws -> ServerInfo
    @State private var outcome: Outcome?

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Button("Probar conexión") {
                Task { await run() }
            }
            .disabled(isRunning)
            result
        }
    }

    @ViewBuilder private var result: some View {
        switch outcome {
        case nil:
            EmptyView()
        case .running:
            ProgressView().controlSize(.small)
        case .success(let info):
            Label(info.summary, systemImage: "checkmark.circle.fill")
                .foregroundStyle(.green)
        case .failure(let message):
            Label(message, systemImage: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange)
                .textSelection(.enabled)
        }
    }

    private var isRunning: Bool {
        if case .running = outcome { true } else { false }
    }

    private func run() async {
        outcome = .running
        do {
            outcome = .success(try await test())
        } catch {
            outcome = .failure(error.localizedDescription)
        }
    }
}

extension ServerInfo {
    var formattedLatency: String {
        latencyMs.formatted(.number.precision(.fractionLength(1))) + " ms"
    }

    var summary: String { "Versión \(version), \(formattedLatency)" }
}
