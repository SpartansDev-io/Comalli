import Foundation

/// Lo que se puede elegir en el árbol de la barra lateral.
enum SidebarItem: Hashable {
    case connection(UUID)
    case database(UUID, name: String)
    /// `name` incluye el esquema si no es `public`.
    case table(UUID, name: String, target: String)
    /// En Redis es el patrón de un grupo de keys.
    case collection(UUID, target: String)
    case object(UUID, DatabaseObject, database: String)

    var connectionID: UUID {
        switch self {
        case .connection(let id), .database(let id, _), .table(let id, _, _), .collection(let id, _),
             .object(let id, _, _): id
        }
    }
}
