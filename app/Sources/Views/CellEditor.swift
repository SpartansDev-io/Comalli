import SwiftUI

/// Para textos de varias líneas y estructuras. Deja el cambio pendiente, igual que
/// escribir en la tabla.
struct CellEditor: View {
    @Environment(\.dismiss) private var dismiss
    let cell: EditedCell
    let allowsNull: Bool
    let apply: (String?) -> Void
    private let original: JSONText
    @State private var text: String
    @State private var isNull: Bool

    init(cell: EditedCell, allowsNull: Bool, apply: @escaping (String?) -> Void) {
        self.cell = cell
        self.allowsNull = allowsNull
        self.apply = apply
        original = JSONText(cell.value ?? "")
        _text = State(initialValue: original.shown)
        _isNull = State(initialValue: cell.value == nil)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Editar \(cell.name)").font(.headline)
            CodeEditor(text: $text, isEditable: !isNull, syntax: isStructure ? .json : nil)
                .border(.separator)
                .opacity(isNull ? 0.4 : 1)
            HStack {
                if allowsNull {
                    Toggle("NULL", isOn: $isNull)
                }
                if isStructure {
                    FormatButton(text: $text)
                }
                Spacer()
                Button("Cancelar", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Aceptar") {
                    apply(newValue)
                    dismiss()
                }
                .keyboardShortcut(.return)
                .disabled(newValue == cell.value)
                .help("Aceptar (⌘↩)")
            }
        }
        .padding()
        .frame(minWidth: 520, minHeight: 320)
    }

    private var newValue: String? { isNull ? nil : original.stored(from: text) }

    private var isStructure: Bool {
        cell.value?.hasPrefix("{") == true || cell.value?.hasPrefix("[") == true
    }
}

struct FormatButton: View {
    @Binding var text: String

    var body: some View {
        let formatted = try? formatJson(text: text)
        Button("Dar formato") {
            text = formatted ?? text
        }
        .disabled(formatted == nil || formatted == text)
    }
}
