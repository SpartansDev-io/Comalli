import SwiftUI

struct ColumnTable: View {
    @Binding var columns: [StructureDraft.Column]

    var body: some View {
        DraftGrid(titles: ["Nombre", "Tipo", "NULL", "Valor por defecto (SQL)", ""]) {
            ForEach($columns) { $column in
                GridRow {
                    TextField("nombre", text: $column.name)
                    TextField("varchar(120)", text: $column.dataType)
                    Toggle("Admite NULL", isOn: $column.isNullable).labelsHidden()
                    TextField("ninguno", text: $column.defaultValue)
                    Text(column.original?.extra ?? "").foregroundStyle(.secondary).lineLimit(1)
                    DropButton(isDropped: $column.isDropped, isNew: column.original == nil) {
                        columns.removeAll { $0.id == column.id }
                    }
                }
                .dropped(column.isDropped)
            }
        } add: {
            columns.append(StructureDraft.Column())
        }
    }
}

struct IndexTable: View {
    @Binding var indexes: [StructureDraft.Index]

    var body: some View {
        DraftGrid(titles: ["Nombre", "Columnas, separadas por comas", "Único"]) {
            ForEach($indexes) { $index in
                let isNew = index.original == nil
                GridRow {
                    TextField("nombre", text: $index.name).disabled(!isNew)
                    TextField("cliente, fecha", text: $index.columns).disabled(!isNew)
                    Toggle("Único", isOn: $index.isUnique).labelsHidden().disabled(!isNew)
                    if index.original?.isPrimary == true {
                        Image(systemName: "key.fill").help("Clave primaria")
                    } else {
                        DropButton(isDropped: $index.isDropped, isNew: isNew) {
                            indexes.removeAll { $0.id == index.id }
                        }
                    }
                }
                .dropped(index.isDropped)
            }
        } add: {
            indexes.append(StructureDraft.Index())
        }
    }
}

struct KeyTable: View {
    @Binding var keys: [StructureDraft.Key]

    var body: some View {
        DraftGrid(titles: ["Nombre", "Columnas", "Tabla", "Sus columnas", "Al borrar"]) {
            ForEach($keys) { $key in
                let isNew = key.original == nil
                GridRow {
                    TextField("nombre", text: $key.name).disabled(!isNew)
                    TextField("cliente_id", text: $key.columns).disabled(!isNew)
                    TextField("clientes", text: $key.table).disabled(!isNew)
                    TextField("id", text: $key.referencedColumns).disabled(!isNew)
                    if isNew {
                        Picker("Al borrar", selection: $key.onDelete) {
                            ForEach(StructureDraft.Key.actions, id: \.self) { Text($0).tag($0) }
                        }
                        .labelsHidden()
                    } else {
                        Text(key.onDelete)
                    }
                    DropButton(isDropped: $key.isDropped, isNew: isNew) {
                        keys.removeAll { $0.id == key.id }
                    }
                }
                .dropped(key.isDropped)
            }
        } add: {
            keys.append(StructureDraft.Key())
        }
    }
}

private struct DraftGrid<Rows: View>: View {
    let titles: [String]
    @ViewBuilder let rows: Rows
    let add: () -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading) {
                Grid(alignment: .leading, horizontalSpacing: 10, verticalSpacing: 6) {
                    GridRow {
                        ForEach(titles, id: \.self) { Text($0).font(.callout).foregroundStyle(.secondary) }
                    }
                    rows
                }
                .textFieldStyle(.roundedBorder)
                Button("Agregar", systemImage: "plus", action: add)
            }
            .padding()
        }
        .frame(maxHeight: .infinity)
    }
}

/// Lo que ya existe se marca y se borra al aplicar; lo recién añadido se quita.
private struct DropButton: View {
    @Binding var isDropped: Bool
    let isNew: Bool
    let remove: () -> Void

    var body: some View {
        Button(isDropped ? "No borrar" : "Borrar", systemImage: isDropped ? "arrow.uturn.backward" : "trash") {
            if isNew {
                remove()
            } else {
                isDropped.toggle()
            }
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
        .help(isDropped ? "No borrar" : "Borrar")
    }
}

private extension View {
    func dropped(_ isDropped: Bool) -> some View {
        opacity(isDropped ? 0.4 : 1)
    }
}
