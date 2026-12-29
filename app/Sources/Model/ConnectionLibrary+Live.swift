import Foundation

extension ConnectionLibrary {
    static func live() -> ConnectionLibrary {
        let relay = IdleClosureRelay()
        let folder = URL.applicationSupportDirectory.appending(path: "Comalli")
        return ConnectionLibrary(
            manager: ConnectionManager(observer: relay),
            idleClosures: relay.closedConnections,
            profileStore: JSONFileStore(fileURL: folder.appending(path: "connections.json")),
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
