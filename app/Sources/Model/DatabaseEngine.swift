enum DatabaseEngine: String, Codable, CaseIterable, Identifiable, Sendable {
    case mysql
    case postgres
    case mongodb
    case redis

    var id: Self { self }

    var displayName: String {
        switch self {
        case .mysql: "MySQL"
        case .postgres: "PostgreSQL"
        case .mongodb: "MongoDB"
        case .redis: "Redis"
        }
    }

    var defaultPort: UInt16 {
        switch self {
        case .mysql: 3306
        case .postgres: 5432
        case .mongodb: 27017
        case .redis: 6379
        }
    }

    var symbolName: String {
        switch self {
        case .mysql: "cylinder.split.1x2"
        case .postgres: "cylinder"
        case .mongodb: "leaf"
        case .redis: "key"
        }
    }

    var databaseFieldLabel: String {
        switch self {
        case .mysql, .postgres: "Base de datos"
        case .mongodb: "Base de autenticación"
        case .redis: "Índice de base (0-15)"
        }
    }

    var queryLabel: String {
        switch self {
        case .mysql, .postgres: "SQL"
        case .mongodb: "Filtro o comando"
        case .redis: "Patrón de keys"
        }
    }

    var reloadLabel: String {
        self == .redis ? "Recargar grupos" : "Recargar bases"
    }

    var initialQuery: String {
        switch self {
        case .mysql: "SHOW TABLES"
        case .postgres: "SELECT table_schema, table_name FROM information_schema.tables ORDER BY 1, 2"
        case .mongodb: "{}"
        case .redis: "*"
        }
    }

    private var systemDatabases: Set<String> {
        switch self {
        case .mysql: ["information_schema", "mysql", "performance_schema", "sys"]
        case .postgres: ["postgres"]
        case .mongodb: ["admin", "config", "local"]
        case .redis: []
        }
    }

    func isSystemTarget(_ target: String) -> Bool {
        let database = target.split(separator: ".").first.map(String.init) ?? target
        return systemDatabases.contains(database)
    }

    /// Nada en los motores que no hablan SQL, que tampoco tienen transacciones.
    var dialect: SqlDialect? {
        switch self {
        case .mysql: .mySql
        case .postgres: .postgres
        case .mongodb, .redis: nil
        }
    }

    var coreEngine: Engine {
        switch self {
        case .mysql: .mySql
        case .postgres: .postgres
        case .mongodb: .mongoDb
        case .redis: .redis
        }
    }
}
