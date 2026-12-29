import SwiftUI

/// Todos los atajos, en una ventana que se puede dejar abierta.
struct ShortcutsView: View {
    static let windowID = "atajos"

    private struct Shortcut: Identifiable {
        let keys: String
        let action: String
        var id: String { keys + action }
    }

    private struct Group: Identifiable {
        let title: String
        let shortcuts: [Shortcut]
        var id: String { title }

        init(_ title: String, _ shortcuts: KeyValuePairs<String, String>) {
            self.title = title
            self.shortcuts = shortcuts.map { Shortcut(keys: $0.key, action: $0.value) }
        }
    }

    private static let groups = [
        Group("Consulta", [
            "⌘↩": "Ejecutar la selección o la sentencia del cursor",
            "⇧⌘↩": "Ejecutar todo",
            "⌘.": "Cancelar",
            "⇧⌘E": "Ver el plan de ejecución",
            "⇧⌘F": "Dar formato",
            "⌘/": "Comentar líneas",
            "⌘F": "Buscar en el texto",
            "Esc": "Autocompletar",
            "⌘Y": "Historial y favoritas"
        ]),
        Group("Tabla", [
            "↩": "Editar la fila elegida",
            "⇥": "Pasar a la celda siguiente",
            "Espacio": "Ver la fila completa",
            "⌘I": "Agregar fila",
            "⇧⌘D": "Duplicar fila",
            "⌫": "Marcar para borrar",
            "⌘S": "Guardar los cambios",
            "⌘F": "Filtrar, con la tabla enfocada",
            "⇧⌘L": "Filtrar, desde cualquier parte",
            "⌘R": "Recargar",
            "⌘← ⌘→": "Página anterior y siguiente"
        ]),
        Group("Navegación", [
            "⌘K ⌘P": "Buscar conexiones, bases, tablas y comandos",
            "⌘T ⌘W": "Abrir y cerrar pestaña",
            "⇧⌘T": "Reabrir la última pestaña cerrada",
            "⇧⌘[ ⇧⌘]": "Pestaña anterior y siguiente",
            "⌘1 a ⌘9": "Ir a una pestaña",
            "⇧⌘R": "Recargar las bases o los grupos de keys",
            "⌘D": "Dividir o unir el panel",
            "⌘N": "Nueva conexión",
            "⇧⌘N": "Nuevo proyecto"
        ])
    ]

    var body: some View {
        Form {
            ForEach(Self.groups) { group in
                Section(group.title) {
                    ForEach(group.shortcuts) { LabeledContent($0.action, value: $0.keys) }
                }
            }
        }
        .formStyle(.grouped)
        .frame(width: 460, height: 620)
    }
}
