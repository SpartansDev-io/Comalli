import AppKit
import UniformTypeIdentifiers

/// Lleva las conexiones a otra Mac. El archivo no incluye contraseñas.
@MainActor
enum ConnectionTransfer {
    static func exportConnections(of library: ConnectionLibrary) {
        reporting(to: library) {
            let panel = NSSavePanel()
            panel.allowedContentTypes = [.json]
            panel.nameFieldStringValue = "Conexiones de Comalli.json"
            panel.message = "Las contraseñas no se incluyen."
            guard await panel.begin() == .OK, let file = panel.url else { return }
            try await JSONFileStore<[ConnectionProfile]>(fileURL: file).save(library.profiles)
        }
    }

    static func importConnections(into library: ConnectionLibrary) {
        reporting(to: library) {
            let panel = NSOpenPanel()
            panel.allowedContentTypes = [.json]
            panel.message = "Se añaden las que falten. Después escribe sus contraseñas en Editar."
            guard await panel.begin() == .OK, let file = panel.url else { return }
            let imported = try await JSONFileStore<[ConnectionProfile]>(fileURL: file).load() ?? []
            if try await library.importProfiles(imported) == 0 {
                library.errorMessage = "No había conexiones nuevas en el archivo."
            }
        }
    }

    private static func reporting(
        to library: ConnectionLibrary,
        _ operation: @escaping @MainActor () async throws -> Void
    ) {
        Task {
            do {
                try await operation()
            } catch {
                library.errorMessage = error.localizedDescription
            }
        }
    }
}
