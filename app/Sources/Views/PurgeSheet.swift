import SwiftUI

/// Confirma un borrado de keys, que Redis no puede deshacer. En producción hay que
/// escribir el nombre de la conexión.
struct PurgeSheet: View {
    @Environment(\.dismiss) private var dismiss
    let workspace: Workspace
    let purge: KeyPurge
    @State private var requestID = UUID().uuidString
    @State private var keyCount: UInt64?
    @State private var typedName = ""
    @State private var isBusy = false
    @State private var errorMessage: String?

    private var profile: ConnectionProfile { workspace.profile }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label(title, systemImage: "trash").font(.headline)
            details
            Text(warning).fixedSize(horizontal: false, vertical: true)
            if profile.isProduction {
                TextField("Escribe «\(profile.name)» para confirmar", text: $typedName)
                    .disabled(isBusy)
            }
            if let errorMessage {
                Label(errorMessage, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            actions
        }
        .padding()
        .frame(width: 440)
        .interactiveDismissDisabled(isBusy)
        .task { await count() }
    }

    private var title: String {
        switch purge {
        case .database: "¿Vaciar la base \(workspace.redisDatabase) de Redis?"
        case .group(let pattern): "¿Borrar todas las keys de \(pattern)?"
        }
    }

    private var warning: String {
        switch purge {
        case .database: "Se borrarán todas sus keys. No se puede deshacer."
        case .group: "También se borrarán las que no se ven en la tabla. No se puede deshacer."
        }
    }

    private var details: some View {
        Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 4) {
            detail("Conexión") {
                HStack {
                    Text(profile.name)
                    if profile.isProduction {
                        Text("PRODUCCIÓN").bold().foregroundStyle(.red)
                    }
                }
            }
            detail("Servidor") { Text("\(profile.host):\(String(profile.port))") }
            detail("Base") { Text(workspace.redisDatabase) }
            if purge == .database {
                detail("Keys") { Text(keyCount.map { $0.formatted() } ?? "…") }
            }
        }
    }

    private func detail(_ title: String, @ViewBuilder value: () -> some View) -> some View {
        GridRow {
            Text(title).foregroundStyle(.secondary)
            value()
        }
    }

    private var actions: some View {
        HStack {
            Spacer()
            if isBusy {
                ProgressView().controlSize(.small)
            }
            Button("Cancelar") {
                if isBusy {
                    workspace.cancelQuery(id: requestID)
                } else {
                    dismiss()
                }
            }
            .keyboardShortcut(.cancelAction)
            Button(purge == .database ? "Vaciar base" : "Borrar keys", role: .destructive, action: run)
                .disabled(!isConfirmed || isBusy)
        }
    }

    /// Al vaciar la base, sin el número de keys no se sabe qué se perdería.
    private var isConfirmed: Bool {
        (purge != .database || keyCount != nil) && (!profile.isProduction || typedName.trimmed == profile.name.trimmed)
    }

    /// Solo para la base completa: contar un grupo obligaría a recorrerla entera.
    private func count() async {
        guard purge == .database else { return }
        do {
            keyCount = try await workspace.countKeys()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func run() {
        isBusy = true
        errorMessage = nil
        Task {
            defer { isBusy = false }
            do {
                try await workspace.purge(purge, id: requestID)
                dismiss()
            } catch {
                errorMessage = error.localizedDescription
                await count()
            }
        }
    }
}
