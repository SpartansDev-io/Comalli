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

    var queryLabel: String {
        switch self {
        case .mysql: "SQL"
        case .mongodb: "Filtro JSON"
        case .redis: "Patrón de keys"
        }
    }

    var initialQuery: String {
        switch self {
        case .mysql: "SHOW TABLES"
        case .mongodb: "{}"
        case .redis: "*"
        }
    }

    private var systemDatabases: Set<String> {
        switch self {
        case .mysql: ["information_schema", "mysql", "performance_schema", "sys"]
        case .mongodb: ["admin", "config", "local"]
        case .redis: []
        }
    }

    func isSystemTarget(_ target: String) -> Bool {
        let database = target.split(separator: ".").first.map(String.init) ?? target
        return systemDatabases.contains(database)
    }

    var coreEngine: Engine {
        switch self {
        case .mysql: .mySql
        case .mongodb: .mongoDb
        case .redis: .redis
        }
    }
}
