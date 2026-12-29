import Foundation

/// Lo que se puede elegir en el árbol de la barra lateral.
enum SidebarItem: Hashable {
    case connection(UUID)
    case database(UUID, name: String)
    /// `name` incluye el esquema si no es `public`.
    case table(UUID, name: String, target: String)
    case collection(UUID, target: String)

    var connectionID: UUID {
        switch self {
        case .connection(let id), .database(let id, _), .table(let id, _, _), .collection(let id, _): id
        }
    }
}
