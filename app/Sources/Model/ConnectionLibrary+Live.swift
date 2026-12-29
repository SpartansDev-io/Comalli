import Foundation

extension ConnectionLibrary {
    static func live() -> ConnectionLibrary {
        let relay = IdleClosureRelay()
        return ConnectionLibrary(
            manager: ConnectionManager(observer: relay),
            idleClosures: relay.closedConnections,
            profileStore: JSONProfileStore(fileURL: JSONProfileStore.defaultFileURL),
            credentialStore: KeychainStore()
        )
    }
}
