import SwiftUI

struct ContentView: View {
    @Environment(ConnectionLibrary.self) private var library
    @Environment(Updater.self) private var updater
    @Environment(\.openWindow) private var openWindow
    @State private var selection: SidebarItem?
    @State private var editedProfile: ConnectionProfile?
    @State private var projectAction: ProjectAction?
    @State private var showsPalette = false
    @State private var profileToDelete: ConnectionProfile?

    var body: some View {
        NavigationSplitView {
            ConnectionTree(
                selection: $selection,
                edit: { editedProfile = $0 },
                delete: { profileToDelete = $0 },
                create: { editedProfile = ConnectionProfile(project: $0) },
                changeProject: { projectAction = $0 }
            )
            .navigationSplitViewColumnWidth(min: 200, ideal: 250)
            .toolbar {
                Button("Nuevo proyecto", systemImage: "folder.badge.plus") { projectAction = .create }
                    .keyboardShortcut("n", modifiers: [.command, .shift])
                    .help("Nuevo proyecto (⇧⌘N)")
                    .disabled(!library.isLoaded)
                Button("Nueva conexión", systemImage: "plus", action: createConnection)
                    .keyboardShortcut("n")
                    .help("Nueva conexión (⌘N)")
                    .disabled(!library.isLoaded)
            }
        } detail: {
            detail
        }
        .onChange(of: selection) { _, selection in
            if case .database(let id, let name) = selection, let profile = library.profile(id: id),
               profile.engine.dialect != nil {
                library.workspace(for: profile).show(database: name)
            }
        }
        .afterPause(in: library.history.entries) { await library.saveHistory() }
        .toolbar {
            Button("Buscar en Comalli", systemImage: "magnifyingglass") { showsPalette = true }
                .keyboardShortcut("k")
                .help("Paleta de comandos (⌘K)")
        }
        .background {
            // El mismo atajo de otros clientes.
            Button("Buscar") { showsPalette = true }
                .keyboardShortcut("p")
                .hidden()
        }
        .sheet(isPresented: $showsPalette) {
            CommandPalette(items: PaletteItems(
                library: library,
                selectedID: selection?.connectionID,
                select: { selection = .connection($0) },
                createConnection: createConnection,
                createProject: { projectAction = .create },
                showShortcuts: { openWindow(id: ShortcutsView.windowID) }
            ).all())
        }
        .sheet(item: $editedProfile) { ConnectionForm(profile: $0) }
        .sheet(item: $projectAction) { ProjectNameSheet(action: $0) }
        .confirmationDialog(
            "¿Borrar «\(profileToDelete?.name ?? "")»?",
            isPresented: $profileToDelete.isPresent(),
            presenting: profileToDelete
        ) { profile in
            Button("Borrar", role: .destructive) {
                Task { await library.delete(profile.id) }
            }
        } message: { _ in
            Text("También se borrará su contraseña de Keychain.")
        }
        .alert(
            "Algo salió mal",
            isPresented: Bindable(library).errorMessage.isPresent(),
            presenting: library.errorMessage
        ) { _ in
            Button("Aceptar") {}
        } message: { message in
            Text(message)
        }
        .alert(
            "Actualizaciones",
            isPresented: Bindable(updater).message.isPresent(),
            presenting: updater.message
        ) { _ in
            Button("Aceptar") {}
        } message: { message in
            Text(message)
        }
    }

    /// En el proyecto de la conexión elegida, que suele ser donde se trabaja.
    private func createConnection() {
        let project = library.profile(id: selection?.connectionID)?.project ?? ""
        editedProfile = ConnectionProfile(project: project)
    }

    @ViewBuilder private var detail: some View {
        if let profile = library.profile(id: selection?.connectionID) {
            ConnectionScreen(
                profile: profile,
                edit: { editedProfile = profile },
                delete: { profileToDelete = profile }
            )
            .id(profile.id)
        } else {
            ContentUnavailableView(
                "Sin conexión seleccionada",
                systemImage: "cylinder.split.1x2",
                description: Text("Elige una conexión del árbol o crea una nueva con ⌘N.")
            )
        }
    }
}
