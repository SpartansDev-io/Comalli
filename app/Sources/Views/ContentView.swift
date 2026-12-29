import SwiftUI

struct ContentView: View {
    @Environment(ConnectionLibrary.self) private var library
    @State private var selection: SidebarItem?
    @State private var editedProfile: ConnectionProfile?
    @State private var showsPalette = false
    @State private var profileToDelete: ConnectionProfile?

    var body: some View {
        NavigationSplitView {
            ConnectionTree(
                selection: $selection,
                edit: { editedProfile = $0 },
                delete: { profileToDelete = $0 }
            )
            .navigationSplitViewColumnWidth(min: 200, ideal: 250)
            .toolbar {
                Button("Nueva conexión", systemImage: "plus") {
                    editedProfile = ConnectionProfile()
                }
                .keyboardShortcut("n")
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
        .sheet(isPresented: $showsPalette) {
            CommandPalette(items: PaletteItems(
                library: library,
                selectedID: selection?.connectionID,
                select: { selection = .connection($0) },
                createConnection: { editedProfile = ConnectionProfile() }
            ).all())
        }
        .sheet(item: $editedProfile) { ConnectionForm(profile: $0) }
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
