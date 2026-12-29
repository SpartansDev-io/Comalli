import SwiftUI

struct CommandPalette: View {
    @Environment(\.dismiss) private var dismiss
    var prompt = "Buscar conexiones, bases, tablas, pestañas o comandos"
    var width: CGFloat = 560
    let items: [PaletteItem]
    @State private var query = ""
    @State private var selection = 0
    @FocusState private var isFocused: Bool

    var body: some View {
        let results = PaletteSearch.results(for: query, in: items)
        VStack(spacing: 0) {
            TextField(prompt, text: $query)
                .textFieldStyle(.plain)
                .font(.title3)
                .padding(12)
                .focused($isFocused)
                .onSubmit { run(at: selection, in: results) }
                .onKeyPress(.downArrow) { move(by: 1, in: results) }
                .onKeyPress(.upArrow) { move(by: -1, in: results) }
                .onChange(of: query) { selection = 0 }
            Divider()
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(Array(results.enumerated()), id: \.element.id) { index, item in
                            PaletteRow(item: item, isSelected: index == selection)
                                .onTapGesture { run(at: index, in: results) }
                        }
                    }
                    .padding(6)
                }
                .onChange(of: selection) { _, selection in
                    if results.indices.contains(selection) {
                        proxy.scrollTo(results[selection].id)
                    }
                }
            }
            .overlay {
                if results.isEmpty {
                    Text("Sin coincidencias").foregroundStyle(.secondary)
                }
            }
        }
        .frame(width: width, height: 380)
        .onAppear { isFocused = true }
        .onExitCommand { dismiss() }
    }

    private func move(by offset: Int, in results: [PaletteItem]) -> KeyPress.Result {
        selection = max(0, min(selection + offset, results.count - 1))
        return .handled
    }

    private func run(at index: Int, in results: [PaletteItem]) {
        guard results.indices.contains(index) else { return }
        dismiss()
        results[index].action()
    }
}

private struct PaletteRow: View {
    let item: PaletteItem
    let isSelected: Bool

    var body: some View {
        HStack {
            Image(systemName: item.symbol).frame(width: 22)
            Text(item.title).lineLimit(1)
            Spacer()
            Text(item.detail).foregroundStyle(.secondary).lineLimit(1)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .background(isSelected ? Color.accentColor.opacity(0.25) : .clear, in: .rect(cornerRadius: 5))
        .contentShape(.rect)
        .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
    }
}
