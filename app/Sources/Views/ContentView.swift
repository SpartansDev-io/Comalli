import SwiftUI

struct ContentView: View {
    @Environment(ConnectionLibrary.self) private var library
    @State private var selection: UUID?
    @State private var editedProfile: ConnectionProfile?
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
        .sheet(item: $editedProfile) { ConnectionForm(profile: $0) }
        .confirmationDialog(
            "¿Borrar «\(profileToDelete?.name ?? "")»?",
            isPresented: isPresent($profileToDelete),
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
            isPresented: isPresent(Bindable(library).errorMessage),
            presenting: library.errorMessage
        ) { _ in
            Button("Aceptar") {}
        } message: { message in
            Text(message)
        }
    }

    @ViewBuilder private var detail: some View {
        if let profile = library.profile(id: selection) {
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

    private func isPresent<Value: Sendable>(_ item: Binding<Value?>) -> Binding<Bool> {
        Binding(
            get: { item.wrappedValue != nil },
            set: { if !$0 { item.wrappedValue = nil } }
        )
    }
}
