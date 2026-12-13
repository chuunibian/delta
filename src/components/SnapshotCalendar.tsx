import { useMemo, useState } from 'react'
import { OnChangeFn, RowSelectionState } from '@tanstack/react-table'
import { Calendar } from './ui/calendar'
import { Checkbox } from './ui/checkbox'
import { ScrollArea } from './ui/scroll-area'
import { SnapshotFile } from './data_table_columns'
import { formatBytes, formatTime } from '@/lib/utils'

interface SnapshotCalendarProps {
    snapshotFiles: SnapshotFile[]
    rowSelection: RowSelectionState
    setRowSelection: OnChangeFn<RowSelectionState>
}

// "2026-10-21 00:46:00" -> "2026-10-21", date_time is already the users local time from the backend
const getDayKey = (dateTime: string) => dateTime.slice(0, 10)

// calendar gives Date objects so make the same day key from it (local time not UTC)
const dateToDayKey = (date: Date) => {
    const month = String(date.getMonth() + 1).padStart(2, '0')
    const day = String(date.getDate()).padStart(2, '0')
    return `${date.getFullYear()}-${month}-${day}`
}

const dayKeyToDate = (dayKey: string) => {
    const [year, month, day] = dayKey.split('-').map(Number)
    return new Date(year, month - 1, day)
}

export function SnapshotCalendar({ snapshotFiles, rowSelection, setRowSelection }: SnapshotCalendarProps) {

    // group snapshots by day, the original index is kept since row selection is keyed by the table row index
    const snapshotsByDay = useMemo(() => {
        const temp: Record<string, { file: SnapshotFile, index: number }[]> = {}

        snapshotFiles.forEach((file, index) => {
            const dayKey = getDayKey(file.date_time)
            if (!temp[dayKey]) temp[dayKey] = []
            temp[dayKey].push({ file, index })
        })

        for (const daySnapshots of Object.values(temp)) {
            daySnapshots.sort((a, b) => a.file.date_sort_key - b.file.date_sort_key) // earliest first in the day
        }

        return temp
    }, [snapshotFiles])

    const snapshotDays = useMemo(() => Object.keys(snapshotsByDay).map(dayKeyToDate), [snapshotsByDay])

    // start on the selected snapshot's day if there is one, otherwise the latest snapshot's day
    const [selectedDay, setSelectedDay] = useState<Date | undefined>(() => {
        const selectedFile = snapshotFiles[parseInt(Object.keys(rowSelection)[0])]
        if (selectedFile) return dayKeyToDate(getDayKey(selectedFile.date_time))

        if (snapshotFiles.length === 0) return undefined
        const latestFile = snapshotFiles.reduce((latest, file) => file.date_sort_key > latest.date_sort_key ? file : latest)
        return dayKeyToDate(getDayKey(latestFile.date_time))
    })

    const daySnapshots = selectedDay ? (snapshotsByDay[dateToDayKey(selectedDay)] ?? []) : []

    // same single select as the table, checking the selected one again unselects it
    const toggleSnapshot = (index: number) => {
        setRowSelection(rowSelection[index] ? {} : { [index]: true })
    }

    return (
        <div className="flex flex-col gap-2 h-[450px]">
            <Calendar
                mode="single"
                required
                selected={selectedDay}
                onSelect={setSelectedDay}
                defaultMonth={selectedDay}
                fixedWeeks // always 6 rows so the list below does not move when changing months
                disabled={(date) => !snapshotsByDay[dateToDayKey(date)]} // only days with snapshots can be picked
                modifiers={{ hasSnapshot: snapshotDays }}
                modifiersClassNames={{
                    hasSnapshot: "after:absolute after:bottom-0.5 after:left-1/2 after:-translate-x-1/2 after:size-1 after:rounded-full after:bg-green-500 after:pointer-events-none"
                }}
                // fill the card width, days are wide instead of square (default) so the calendar still leaves room for the list
                classNames={{
                    root: "w-full",
                    week: "mt-1 flex w-full",
                    day: "group/day relative h-(--cell-size) w-full p-0 text-center select-none [&:first-child[data-selected=true]_button]:rounded-l-md [&:last-child[data-selected=true]_button]:rounded-r-md",
                    day_button: "aspect-auto h-full",
                }}
                className="rounded-md border"
            />

            <div className="flex flex-col flex-1 min-h-0 gap-1">
                <p className="text-sm font-medium">
                    {selectedDay
                        ? `${daySnapshots.length} snapshot(s) on ${selectedDay.toLocaleDateString('en-US', { dateStyle: 'long' })}`
                        : "No snapshot files."}
                </p>

                <ScrollArea className="flex-1 min-h-0 rounded-md border bg-stone-950">
                    {daySnapshots.map(({ file, index }) => (
                        <label
                            key={index}
                            className={`flex flex-row items-center gap-3 px-3 py-2 text-sm cursor-pointer border-b hover:bg-muted/50 ${rowSelection[index] ? 'bg-green-950' : ''}`}
                        >
                            <Checkbox checked={!!rowSelection[index]} onCheckedChange={() => toggleSnapshot(index)}></Checkbox>
                            <p className="tabular-nums">{formatTime(file.date_time)}</p>
                            <p className="text-muted-foreground">{file.drive_letter}</p>
                            <p className="ml-auto tabular-nums">{formatBytes(file.size)}</p>
                        </label>
                    ))}
                </ScrollArea>
            </div>
        </div>
    )
}
