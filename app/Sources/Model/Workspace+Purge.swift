import Foundation

/// Keys de Redis que se van a borrar juntas.
enum KeyPurge: Hashable {
    case database
    case group(pattern: String)

    var pattern: String? {
        switch self {
        case .database: nil
        case .group(let pattern): pattern
        }
    }
}

extension Workspace {
    var allowsPurge: Bool { profile.engine == .redis && !profile.isReadOnly }

    var redisDatabase: String { profile.database.trimmed.nilIfEmpty ?? "0" }

    func countKeys() async throws -> UInt64 {
        guard let library else { throw ConnectionError.NotConnected }
        return try await library.countKeys(on: profile)
    }

    /// `id` permite cancelarlo con `cancelQuery`.
    func purge(_ purge: KeyPurge, id: String) async throws {
        guard let library else { throw ConnectionError.NotConnected }
        guard !profile.isReadOnly else { throw CellEditError.readOnly }
        let deleted: UInt64
        do {
            deleted = try await library.purge(PurgeRequest(id: id, pattern: purge.pattern), on: profile)
        } catch {
            throw ConnectionFailure(
                reason: error.localizedDescription + " Es posible que ya se hayan borrado keys: recarga para verlo."
            )
        }
        for tab in visibleTabs {
            await tab.showFirstPage()
        }
        if keyGroups != nil {
            await reloadSchema()
        }
        selectedTab?.notice = deleted == 1 ? "Se borró 1 key" : "Keys borradas: \(deleted)"
    }
}
