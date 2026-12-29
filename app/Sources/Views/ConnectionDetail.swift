import SwiftUI

struct ConnectionDetail: View {
    @Environment(ConnectionLibrary.self) private var library
    let profile: ConnectionProfile
    let edit: () -> Void
    let delete: () -> Void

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
                LabeledContent("TLS", value: profile.usesTLS ? "Sí" : "No")
            }
        }
        .formStyle(.grouped)
        .navigationTitle(profile.name)
        .toolbar {
            ConnectionToggle(profile: profile)
            Button("Editar", systemImage: "pencil", action: edit)
                .disabled(status == .connecting)
            Button("Borrar", systemImage: "trash", action: delete)
                .disabled(status == .connecting)
        }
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
