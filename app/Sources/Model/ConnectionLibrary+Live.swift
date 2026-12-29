import Foundation

extension ConnectionLibrary {
    /// Las pruebas arrancan la app completa; la variable evita que toquen los
    /// datos reales.
    private static var dataFolder: URL {
        ProcessInfo.processInfo.environment["COMALLI_DATA_FOLDER"].map { URL(filePath: $0) }
            ?? .applicationSupportDirectory.appending(path: "Comalli")
    }

    static func live() -> ConnectionLibrary {
        let relay = IdleClosureRelay()
        let folder = dataFolder
        return ConnectionLibrary(
            manager: ConnectionManager(observer: relay),
            idleClosures: relay.closedConnections,
            profileStore: JSONFileStore(fileURL: folder.appending(path: "connections.json")),
            projectStore: JSONFileStore(fileURL: folder.appending(path: "projects.json")),
            credentialStore: KeychainStore(),
            workspaces: WorkspaceRegistry(
                store: JSONFileStore(fileURL: folder.appending(path: "tabs.json"))
            ),
            history: QueryHistory(
                store: JSONFileStore(fileURL: folder.appending(path: "history.json"))
            )
        )
    }
}
