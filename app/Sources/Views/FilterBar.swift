import SwiftUI

/// Filtros aplicados al resultado y uno nuevo por escribir.
struct FilterBar: View {
    private static let redisKinds = ["string", "hash", "list", "set", "zset", "ReJSON-RL", "stream"]

    let tab: QueryTab
    let engine: DatabaseEngine
    @State private var column = ""
    @State private var comparison = FilterOperator.equals
    @State private var value = ""
    @FocusState private var isFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if !tab.refinement.filters.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack {
                        ForEach(tab.refinement.filters, id: \.self) { filter in
                            FilterChip(filter: filter) { Task { await tab.removeFilter(filter) } }
                        }
                    }
                }
            }
            if tab.isFiltering && !tab.filterableColumns.isEmpty {
                newFilter
            }
        }
        .disabled(tab.isRunning)
        .controlSize(.small)
        .padding(8)
    }

    private var newFilter: some View {
        HStack {
            Picker("Columna", selection: $column) {
                ForEach(Array(Set(tab.filterableColumns)).sorted(), id: \.self) { Text($0).tag($0) }
            }
            .frame(maxWidth: 220)
            if engine == .redis {
                Picker("Tipo", selection: $value) {
                    ForEach(Self.redisKinds, id: \.self) { Text($0).tag($0) }
                }
                .frame(maxWidth: 160)
            } else {
                Picker("Comparación", selection: $comparison) {
                    ForEach(FilterOperator.all, id: \.self) { Text($0.label).tag($0) }
                }
                .frame(maxWidth: 110)
                TextField("Valor", text: $value)
                    .focused($isFocused)
                    .onSubmit(add)
            }
            Button("Filtrar", action: add)
            Button("Cerrar", systemImage: "xmark") { tab.isFiltering = false }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
                .keyboardShortcut(.cancelAction)
        }
        .labelsHidden()
        .textFieldStyle(.roundedBorder)
        .onAppear(perform: prepare)
        .onChange(of: tab.filterableColumns) { prepare() }
    }

    private func prepare() {
        if !tab.filterableColumns.contains(column) {
            column = tab.filterableColumns.first ?? ""
        }
        if engine == .redis && value.isEmpty {
            value = Self.redisKinds[0]
        }
        isFocused = true
    }

    private func add() {
        let filter = CellFilter(column: column, operator: comparison, value: value)
        Task { await tab.addFilter(filter) }
    }
}

private struct FilterChip: View {
    let filter: CellFilter
    let remove: () -> Void

    var body: some View {
        Button(action: remove) {
            HStack(spacing: 4) {
                Text("\(filter.column) \(filter.operator.label) \(filter.value ?? "NULL")").lineLimit(1)
                Image(systemName: "xmark").imageScale(.small)
            }
            .frame(maxWidth: 260)
        }
        .help("Quitar este filtro")
    }
}
