import React, { useState } from 'react'
import { Card, CardContent, CardFooter, CardHeader, CardTitle } from './ui/card'
import { Separator } from '@/components/ui/separator'
import { Button } from './ui/button'

import { invoke } from '@tauri-apps/api/core';
import { snapshotStore, useErrorStore, userStore } from './store'
import { formatBytes, formatDateTime } from '@/lib/utils'

import { DirView } from '@/types'


interface SplashPageProps {
    setWhichField: React.Dispatch<React.SetStateAction<boolean>>;
}


const LoadSnapshotCard: React.FC<SplashPageProps> = ({ setWhichField }) => {

    // Card reads the snapshot file selected in the splash page table
    const snapshotFile = userStore((state) => state.prevSnapshotFilePath)

    const snapshotFiles = snapshotStore((state) => state.previousSnapshots)

    const setSnapshotFlag = userStore((state) => state.setSnapshotFlag)

    const setCurrentBackendError = useErrorStore((state) => state.setCurrentBackendError)

    const [loadButtonState, setLoadButtonState] = useState<boolean>(false); // false = not loading, true = loading

    // match selected file name back to its table row to show the details
    const selectedSnapshot = snapshotFiles.find((file) => `${file.drive_letter}_${file.date_sort_key}_${file.size}` === snapshotFile)

    const runLoad = async () => {
        if (loadButtonState || snapshotFile === "") return;

        try {

            setLoadButtonState(true)

            const result = await invoke<DirView>('load_snapshot_from_memory', { snapshotFile });

            setSnapshotFlag(false) // loaded snapshot has nothing to compare to so lazy load requests are no diff

            const zustandInitFunc = userStore.getState().initDirData;

            zustandInitFunc(result, result.name); // root of a loaded snapshot has the full scanned path as its name

            setWhichField(false); // state switch to analytics screen

        } catch (e) {
            setCurrentBackendError(e)
        } finally {
            setLoadButtonState(false)
        }
    }


    return (
        <Card className='w-[28rem] p-7'>
            <CardHeader>
                <CardTitle>Load Snapshot</CardTitle>
            </CardHeader>
            <CardContent>
                <div className="flex flex-col space-y-5">
                    <p className="text-sm leading-none font-medium">Selected Snapshot</p>
                    {selectedSnapshot ? (
                        <div className="grid gap-1 text-sm">
                            <p>Drive: {selectedSnapshot.drive_letter}</p>
                            <p>Date: {formatDateTime(selectedSnapshot.date_time)}</p>
                            <p>Size: {formatBytes(selectedSnapshot.size)}</p>
                        </div>
                    ) : (
                        <p className="text-muted-foreground text-sm">
                            Select a snapshot from the table to load
                        </p>
                    )}

                    <Separator></Separator>

                    <p className="text-muted-foreground text-sm">
                        View a saved snapshot without scanning the disk. Only snapshots saved with Store Names can be loaded. Comparing and saving are not available for a loaded snapshot.
                    </p>
                </div>
            </CardContent>
            <CardFooter>
                <div className="w-full flex flex-row items-center justify-center gap-3">
                    <Button variant="outline" disabled={loadButtonState || snapshotFile === ""} onClick={() => runLoad()}>
                        {loadButtonState ? "Loading..." : "Load"}
                    </Button>
                </div>
            </CardFooter>
        </Card>
    )
}

export default LoadSnapshotCard
