import {
    Tabs,
    TabsContent,
    TabsList,
    TabsTrigger,
} from "@/components/ui/tabs"
import { OnChangeFn, RowSelectionState } from "@tanstack/react-table"
import { DataTable } from "./data_table"
import { columns, SnapshotFile } from "./data_table_columns"
import { SnapshotCalendar } from "./SnapshotCalendar"

interface SnapshotTabsProps {
    snapshotFiles: SnapshotFile[]
    rowSelection: RowSelectionState
    setRowSelection: OnChangeFn<RowSelectionState>
}

// Both views share the same row selection so picking in either one selects the same snapshot
export function SnapshotTabs({ snapshotFiles, rowSelection, setRowSelection }: SnapshotTabsProps) {
    return (
        <Tabs defaultValue="list" className="min-w-[400px]"> {/* min width so the card does not shrink when switching to calendar */}
            <TabsList>
                <TabsTrigger value="list">List</TabsTrigger>
                <TabsTrigger value="calendar">Calendar</TabsTrigger>
            </TabsList>
            <TabsContent value="list">
                <DataTable columns={columns} data={snapshotFiles} rowSelection={rowSelection} setRowSelection={setRowSelection}></DataTable>
            </TabsContent>
            <TabsContent value="calendar">
                <SnapshotCalendar snapshotFiles={snapshotFiles} rowSelection={rowSelection} setRowSelection={setRowSelection}></SnapshotCalendar>
            </TabsContent>
        </Tabs>
    )
}
