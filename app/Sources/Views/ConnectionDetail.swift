import SwiftUI

struct ConnectionDetail: View {
    @Environment(ConnectionLibrary.self) private var library
    let profile: ConnectionProfile

    var body: some View {
        let status = library.status(of: profile.id)
        Form {
            Section("Estado") {
                LabeledContent("Conexión") {
                    HStack {
                        StatusIndicator(status: status)
                        Text(status.label)
                    }
                }
                statusDetail(status)
                ConnectionTestButton {
                    let password = try await library.password(for: profile.id)
                    return try await library.test(profile, password: password)
                }
            }
            Section("Servidor") {
                LabeledContent("Motor", value: profile.engine.displayName)
                LabeledContent("Dirección", value: "\(profile.host):\(String(profile.port))")
                if let username = profile.username.nilIfEmpty {
                    LabeledContent("Usuario", value: username)
                }
                if let database = profile.database.nilIfEmpty {
                    LabeledContent(profile.engine.databaseFieldLabel, value: database)
                }
                if profile.ssh.isEnabled {
                    LabeledContent("Túnel SSH", value: profile.ssh.host)
                }
                LabeledContent("TLS", value: profile.usesTLS ? "Sí" : "No")
                LabeledContent("Solo lectura", value: profile.isReadOnly ? "Sí" : "No")
            }
        }
        .formStyle(.grouped)
    }

    @ViewBuilder
    private func statusDetail(_ status: ConnectionStatus) -> some View {
        switch status {
        case .inactive, .connecting:
            EmptyView()
        case .connected(let info):
            LabeledContent("Versión", value: info.version)
            LabeledContent("Latencia") {
                HStack {
                    Text(info.formattedLatency)
                    Button("Medir de nuevo", systemImage: "arrow.clockwise") {
                        Task { await library.refreshLatency(of: profile.id) }
                    }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                }
            }
        case .failed(let message):
            Text(message).textSelection(.enabled)
        }
    }
}
