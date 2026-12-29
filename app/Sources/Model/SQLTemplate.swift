import Foundation

/// Puntos de partida para lo que se hace escribiendo una sentencia.
enum SQLTemplate {
    static func emptying(collection: String) -> String {
        let name = collection
            .replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "\"", with: "\\\"")
        return "db.getCollection(\"\(name)\").deleteMany({})"
    }

    static func table(dialect: SqlDialect) -> String {
        let id = switch dialect {
        case .mySql: "id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY"
        case .postgres: "id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY"
        }
        return """
        CREATE TABLE nueva_tabla (
          \(id),
          nombre VARCHAR(120) NOT NULL,
          creado TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
        )
        """
    }

    static func object(_ kind: ObjectKind, dialect: SqlDialect) -> String {
        switch (kind, dialect) {
        case (.view, _): "CREATE VIEW nueva_vista AS\nSELECT 1 AS uno"
        case (.event, _): event
        case (.procedure, .mySql): "CREATE PROCEDURE nuevo_procedimiento(IN p_id INT)\nBEGIN\n  SELECT p_id;\nEND"
        case (.function, .mySql):
            "CREATE FUNCTION nueva_funcion(p_a INT) RETURNS INT DETERMINISTIC\nBEGIN\n  RETURN p_a + 1;\nEND"
        case (.trigger, .mySql):
            "CREATE TRIGGER nuevo_trigger BEFORE INSERT ON tabla\nFOR EACH ROW\nBEGIN\n  SET NEW.columna = 1;\nEND"
        case (.procedure, .postgres):
            "CREATE PROCEDURE nuevo_procedimiento(p_id integer)\nLANGUAGE plpgsql AS $$\nBEGIN\n  NULL;\nEND;\n$$"
        case (.function, .postgres):
            "CREATE FUNCTION nueva_funcion(p_a integer) RETURNS integer\n"
                + "LANGUAGE plpgsql AS $$\nBEGIN\n  RETURN p_a + 1;\nEND;\n$$"
        case (.trigger, .postgres):
            "CREATE TRIGGER nuevo_trigger BEFORE INSERT ON tabla\nFOR EACH ROW EXECUTE FUNCTION funcion_del_trigger()"
        }
    }

    private static let event = """
    CREATE EVENT nuevo_evento
    ON SCHEDULE EVERY 1 DAY
    DO
      DELETE FROM tabla WHERE creado < NOW() - INTERVAL 30 DAY
    """
}

extension ObjectKind {
    static let all: [ObjectKind] = [.view, .procedure, .function, .trigger, .event]

    static func available(in dialect: SqlDialect) -> [ObjectKind] {
        dialect == .mySql ? all : all.filter { $0 != .event }
    }

    var pluralName: String {
        switch self {
        case .view: "Vistas"
        case .procedure: "Procedimientos"
        case .function: "Funciones"
        case .trigger: "Triggers"
        case .event: "Eventos"
        }
    }

    var newTitle: String {
        switch self {
        case .view: "Nueva vista"
        case .procedure: "Nuevo procedimiento"
        case .function: "Nueva función"
        case .trigger: "Nuevo trigger"
        case .event: "Nuevo evento"
        }
    }

    var symbolName: String {
        switch self {
        case .view: "eye"
        case .procedure: "gearshape"
        case .function: "function"
        case .trigger: "bolt"
        case .event: "calendar"
        }
    }
}

extension DatabaseObject {
    var displayName: String {
        let path = [schema == "public" ? nil : schema, name].compactMap(\.self).joined(separator: ".")
        return arguments.map { "\(path)(\($0))" } ?? path
    }
}
