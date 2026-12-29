import SwiftUI

struct WorkspaceSheetView: View {
    let workspace: Workspace
    let sheet: WorkspaceSheet

    var body: some View {
        switch sheet {
        case .table(let path):
            StructureSheet(workspace: workspace, path: path)
        case .object(let object, let database):
            ObjectEditor(workspace: workspace, object: object, kind: object.kind, database: database)
        case .newObject(let kind, let database):
            ObjectEditor(workspace: workspace, object: nil, kind: kind, database: database)
        case .purge(let purge):
            PurgeSheet(workspace: workspace, purge: purge)
        }
    }
}
