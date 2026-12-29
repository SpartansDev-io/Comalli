import AppKit
import SwiftUI

/// La fila, el documento o la key completa. Valida mientras se escribe y no se
/// cierra si falla al guardar.
struct RowViewer: View {
    @Environment(\.dismiss) private var dismiss
    let document: OpenDocument
    let save: (String) async throws -> Void
    @State private var text: String
    @State private var isSaving = false
    @State private var errorMessage: String?
    @State private var asksToDiscard = false

    init(document: OpenDocument, save: @escaping (String) async throws -> Void) {
        self.document = document
        self.save = save
        _text = State(initialValue: document.text.shown)
    }

    var body: some View {
        VStack(spacing: 0) {
            if document.isNew {
                Text("Nueva fila").font(.headline).padding(8)
            }
            CodeEditor(
                text: $text,
                isEditable: isEditable && !isSaving,
                syntax: showsJSON ? .json : nil
            )
            Divider()
            if let message = errorMessage ?? problem {
                Label(message, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding([.horizontal, .top])
            } else if isBrokenJSON {
                NoticeLabel(
                    message: "Ya no es un JSON válido. Se guardará tal como está escrito.",
                    kind: .information
                )
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding([.horizontal, .top])
            } else if let obstacle = document.obstacle {
                Label(obstacle, systemImage: "lock")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding([.horizontal, .top])
            }
            actions
        }
        .frame(minWidth: 640, minHeight: 540)
        .onChange(of: text) { errorMessage = nil }
        .interactiveDismissDisabled(isChanged)
        .confirmationDialog("¿Descartar los cambios?", isPresented: $asksToDiscard) {
            Button("Descartar", role: .destructive) { dismiss() }
        }
    }

    private var actions: some View {
        HStack {
            Button("Copiar") {
                NSPasteboard.general.replace(with: text)
            }
            if isEditable {
                if showsJSON {
                    FormatButton(text: $text)
                }
                Button("Revertir") { text = document.text.shown }
                    .disabled(!isChanged)
            }
            Spacer()
            Button(isChanged ? "Cancelar" : "Cerrar") {
                if isChanged {
                    asksToDiscard = true
                } else {
                    dismiss()
                }
            }
            .keyboardShortcut(.cancelAction)
            if isEditable {
                Button("Guardar") {
                    Task { await submit() }
                }
                .keyboardShortcut("s")
                .disabled(!(isChanged || document.isNew) || problem != nil || isSaving)
                .help("Guardar (⌘S)")
            }
        }
        .padding()
    }

    private var isEditable: Bool { document.obstacle == nil }
    private var isChanged: Bool { text != document.text.shown }
    private var showsJSON: Bool { document.isJSON || document.text.isJSON }

    /// Un texto de Redis puede dejar de ser JSON a propósito: se avisa sin impedirlo.
    private var isBrokenJSON: Bool {
        guard !document.isJSON, document.text.isJSON, isChanged else { return false }
        return (try? validateJson(text: text)) == nil
    }

    private var problem: String? {
        guard document.isJSON, isChanged else { return nil }
        do {
            try validateJson(text: text)
            return nil
        } catch ConnectionError.InvalidQuery(let detail) {
            return detail
        } catch {
            return error.localizedDescription
        }
    }

    private func submit() async {
        isSaving = true
        defer { isSaving = false }
        do {
            try await save(text)
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
