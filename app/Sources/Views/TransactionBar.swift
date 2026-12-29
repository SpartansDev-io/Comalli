import SwiftUI

struct TransactionBar: View {
    @Environment(ConnectionLibrary.self) private var library
    let workspace: Workspace

    var body: some View {
        HStack {
            Label("Transacción abierta en esta conexión", systemImage: "arrow.triangle.2.circlepath")
                .bold()
            Text("Se deshace sola tras \(timeout / 60) min sin actividad.")
                .foregroundStyle(.secondary)
            Spacer()
            Button("Deshacer") { end(commit: false) }
            Button("Confirmar") { end(commit: true) }
                .buttonStyle(.borderedProminent)
        }
        .font(.callout)
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(.orange.opacity(0.2))
        .task(id: workspace.activity) {
            try? await Task.sleep(for: .seconds(timeout + 1))
            if !Task.isCancelled {
                await workspace.refreshTransaction()
            }
        }
    }

    private var timeout: UInt64 { transactionTimeoutSeconds() }

    private func end(commit: Bool) {
        Task {
            do {
                try await workspace.endTransaction(commit: commit)
            } catch {
                library.errorMessage = error.localizedDescription
            }
        }
    }
}
