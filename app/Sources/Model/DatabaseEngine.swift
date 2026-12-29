enum DatabaseEngine: String, Codable, CaseIterable, Identifiable, Sendable {
    case mysql
    case mongodb
    case redis

    var id: Self { self }

    var displayName: String {
        switch self {
        case .mysql: "MySQL"
        case .mongodb: "MongoDB"
        case .redis: "Redis"
        }
    }

    var defaultPort: UInt16 {
        switch self {
        case .mysql: 3306
        case .mongodb: 27017
        case .redis: 6379
        }
    }

    var symbolName: String {
        switch self {
        case .mysql: "cylinder.split.1x2"
        case .mongodb: "leaf"
        case .redis: "key"
        }
    }

    var databaseFieldLabel: String {
        switch self {
        case .mysql: "Base de datos"
        case .mongodb: "Base de autenticación"
        case .redis: "Índice de base (0-15)"
        }
    }

    var coreEngine: Engine {
        switch self {
        case .mysql: .mySql
        case .mongodb: .mongoDb
        case .redis: .redis
        }
    }
}
