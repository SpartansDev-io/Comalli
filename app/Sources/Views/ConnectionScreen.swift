import SwiftUI

struct ConnectionScreen: View {
    private enum Tab: String, CaseIterable, Identifiable {
        case data = "Datos"
        case connection = "Conexión"
        var id: Self { self }
    }

    @Environment(ConnectionLibrary.self) private var library
    let profile: ConnectionProfile
    let edit: () -> Void
    let delete: () -> Void
    @State private var tab = Tab.data

    var body: some View {
        let isConnecting = library.status(of: profile.id) == .connecting
        VStack(spacing: 0) {
            if profile.isProduction {
                ProductionBanner(isReadOnly: profile.isReadOnly)
            }
            switch tab {
            case .data:
                WorkspaceView(workspace: library.workspace(for: profile))
            case .connection:
                ConnectionDetail(profile: profile)
            }
        }
        .sheet(item: Bindable(library.workspace(for: profile)).sheet) { sheet in
            WorkspaceSheetView(workspace: library.workspace(for: profile), sheet: sheet)
        }
        .navigationTitle(profile.name)
        .navigationSubtitle(library.status(of: profile.id).label)
        .toolbar {
            Picker("Vista", selection: $tab) {
                ForEach(Tab.allCases) { Text($0.rawValue).tag($0) }
            }
            .pickerStyle(.segmented)
            ConnectionToggle(profile: profile)
            Button(profile.engine.reloadLabel, systemImage: "arrow.triangle.2.circlepath") {
                Task { await library.workspace(for: profile).reloadSchema() }
            }
            .disabled(isConnecting || library.workspace(for: profile).isReloading)
            .help("\(profile.engine.reloadLabel) (⇧⌘R)")
            Button("Editar", systemImage: "pencil", action: edit)
                .disabled(isConnecting)
            Button("Borrar", systemImage: "trash", action: delete)
                .disabled(isConnecting)
        }
    }
}

private struct ProductionBanner: View {
    let isReadOnly: Bool

    var body: some View {
        Label(
            isReadOnly ? "PRODUCCIÓN, solo lectura" : "PRODUCCIÓN, con escritura habilitada",
            systemImage: isReadOnly ? "lock.fill" : "exclamationmark.triangle.fill"
        )
        .font(.callout.bold())
        .foregroundStyle(.white)
        .frame(maxWidth: .infinity)
        .padding(.vertical, 5)
        .background(Color(red: 0.75, green: 0.1, blue: 0.1))
    }
}
