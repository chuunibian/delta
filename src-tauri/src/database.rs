use chrono::Local;
use chrono::NaiveDateTime;
use rusqlite::{params, Connection};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::Path;
use std::time::SystemTime;

use crate::disk::hash_path_id;
use crate::error::AppError;
use crate::model::{self, BackendState, Node, SnapshotDbMeta};
use crate::platform::clean_disk_name;

pub struct SnapshotRecord {
    pub id: i64,
    pub size: i64, // sqlite limitation but should be big enough
    pub dir_flag: bool,
    pub sub_folder_count: i64,
    pub sub_file_count: i64,
}

// Full row of the snapshot table, used when loading a whole snapshot back into memory
struct SnapshotTreeRecord {
    id: i64,
    size: i64,
    dir_flag: bool,
    sub_folder_count: i64,
    sub_file_count: i64,
    parent_id: i64,
    name: Option<String>, // may be null
}

// Specifically for loading in a record into memory from snapshot file
impl SnapshotTreeRecord {
    fn into_dir(
        self,
        subdirs: HashMap<String, model::Dir>,
        files: HashMap<String, model::File>,
    ) -> model::Dir {
        model::Dir {
            name: self.name.unwrap_or(self.id.to_string()),
            files,
            subdirs,
            meta: model::DirMeta {
                size: self.size as u64,
                num_files: self.sub_file_count as u64,
                num_subdir: self.sub_folder_count as u64,
                created: SystemTime::UNIX_EPOCH,
                modified: SystemTime::UNIX_EPOCH,
            },
            id: self.id as u64,
        }
    }

    fn into_file(self) -> model::File {
        model::File {
            meta: model::FileMeta {
                size: self.size as u64,
                created: SystemTime::UNIX_EPOCH,
                modified: SystemTime::UNIX_EPOCH,
            },
            name: self.name.unwrap_or(self.id.to_string()),
            id: self.id as u64,
        }
    }
}

// This for query stats for a specific ID
// currently used when calling from a Dir object (Dir object .function get data)
// Overall not needed can both use utility way but just keeping both separate
pub fn query_stats_from_id(
    dir: &model::Dir,
    state: tauri::State<BackendState>,
    prev_snapshot_file_path: String,
) -> Result<SnapshotRecord, AppError> {
    let prev_data_db_path: std::path::PathBuf = state
        .local_appdata_path
        .as_ref()
        .unwrap()
        .join("tempsnapshot")
        .join(format!("{}.db", prev_snapshot_file_path));

    let default_record = SnapshotRecord {
        id: dir.id as i64,
        size: 0,
        dir_flag: true,
        sub_folder_count: 0,
        sub_file_count: 0,
    };

    let try_fetch = || -> Result<SnapshotRecord, rusqlite::Error> {
        let conn = Connection::open(&prev_data_db_path)?;

        let stats = conn.query_row(
            "SELECT * FROM snapshot WHERE id == ?1",
            [dir.id as i64], // this needs conv since id is u64 but sqllite cannot recog that
            |row| {
                Ok(SnapshotRecord {
                    id: row.get(0)?,
                    size: row.get(1)?,
                    dir_flag: row.get(2)?,
                    sub_folder_count: row.get(3)?,
                    sub_file_count: row.get(4)?,
                })
            },
        )?;

        Ok(stats)
    };

    let final_stats = try_fetch().unwrap_or(default_record);

    Ok(final_stats)
}

// Used as utility for any given hashed ID and correct path to DB file
// Will return row if there is, if there is not then throws error (no defaults)
pub fn query_stats_from_id_utility(id: u64, db_path: &Path) -> Result<SnapshotRecord, AppError> {
    let try_fetch = || -> Result<SnapshotRecord, rusqlite::Error> {
        let conn = Connection::open(&db_path)?;

        let stats = conn.query_row(
            "SELECT * FROM snapshot WHERE id == ?1",
            [id as i64], // this needs conv since id is u64 but sqllite cannot recog that
            |row| {
                Ok(SnapshotRecord {
                    id: row.get(0)?,
                    size: row.get(1)?,
                    dir_flag: row.get(2)?,
                    sub_folder_count: row.get(3)?,
                    sub_file_count: row.get(4)?,
                })
            },
        )?;

        Ok(stats)
    };

    let stats = try_fetch()?;

    Ok(stats)
}

// Needs a parameter for which db file to actually query from
pub fn query_children_stats_from_parent_id(
    parent_dir: &model::Dir,
    state: tauri::State<BackendState>,
    prev_snapshot_file_path: String,
) -> Result<HashMap<u64, SnapshotRecord>, AppError> {
    let prev_data_db_path: std::path::PathBuf = state
        .local_appdata_path
        .as_ref()
        .unwrap()
        .join("tempsnapshot")
        .join(format!("{}.db", prev_snapshot_file_path));

    let parent_id = parent_dir.id;

    let conn = Connection::open(&prev_data_db_path)?;
    let mut stmt = conn.prepare("SELECT * FROM snapshot WHERE parent_id == ?")?;
    let mut rows = stmt.query([parent_id as i64])?; // rows match to snapshot record

    let mut temp_ht: HashMap<u64, SnapshotRecord> = HashMap::new();

    while let Some(row) = rows.next()? {
        let entry: SnapshotRecord = SnapshotRecord {
            id: (row.get(0)?),
            size: (row.get(1)?),
            dir_flag: (row.get(2)?),
            sub_folder_count: (row.get(3)?),
            sub_file_count: (row.get(4)?),
        };

        temp_ht.insert(entry.id as u64, entry); // for each row insert into the hash map
    }

    return Ok(temp_ht);
}

// write to that string as db file name, and the frontend is sending that name over
// TODO change selected_disk_letter to drive name! For linux need to handle it
#[tauri::command]
pub async fn write_current_tree(
    state: tauri::State<'_, BackendState>,
    selected_disk: String,
    store_names_flag: bool, // names are needed to load the snapshot later but take more space
) -> Result<(), AppError> {
    let guard = state.file_tree.lock().unwrap();
    if guard.is_none() {
        return Ok(());
    }
    let root_ref = guard.as_ref().unwrap();
    let root_size_bytes = root_ref.meta.size;

    let local_time = Local::now();

    let selected_disk_name = clean_disk_name(&selected_disk)?;

    let temp_data_db_path = state
        .local_appdata_path
        .as_ref()
        .unwrap()
        .join("tempsnapshot")
        .join(format!(
            "{}_{}_{}.db",
            selected_disk_name,
            local_time.format("%Y%m%d%H%M").to_string(),
            root_size_bytes.to_string()
        ));

    let mut conn = Connection::open(&temp_data_db_path)?;

    // ?? Set Pragmas for speed (since this is temp data)
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;  
         PRAGMA cache_size = 10000;",
    )?;

    let name_column = if store_names_flag { ", name TEXT" } else { "" };

    conn.execute(
        &format!(
            "CREATE TABLE IF NOT EXISTS snapshot (
            id INTEGER PRIMARY KEY,
            size INTEGER NOT NULL,
            dir_flag INTEGER NOT NULL,
            sub_folder_count INTEGER DEFAULT 0,
            sub_file_count INTEGER DEFAULT 0,
            parent_id INTEGER{}
        )",
            name_column
        ),
        [],
    )?;

    // template insert sql str, either with or without name col
    let insert_sql = if store_names_flag {
        "INSERT OR REPLACE INTO snapshot (id, size, dir_flag, sub_folder_count, sub_file_count, parent_id, name)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
    } else {
        "INSERT OR REPLACE INTO snapshot (id, size, dir_flag, sub_folder_count, sub_file_count, parent_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
    };

    let temp_transaction = conn.transaction()?;

    {
        let mut stmt = temp_transaction.prepare(insert_sql)?;

        let mut stack = Vec::new();
        stack.push((Node::Dir(root_ref), 0));

        while let Some((node, real_parent_id)) = stack.pop() {
            let id: i64;
            let size: i64;
            let dir_flag: bool;
            let sub_folder_count: i64;
            let sub_file_count: i64;
            let name: &str;

            match node {
                Node::File(temp_file) => {
                    id = temp_file.id as i64;
                    size = temp_file.meta.size as i64;
                    dir_flag = false;
                    sub_folder_count = 0;
                    sub_file_count = 0;
                    name = &temp_file.name;
                }
                Node::Dir(temp_dir) => {
                    id = temp_dir.id as i64;
                    size = temp_dir.meta.size as i64;
                    dir_flag = true;
                    sub_folder_count = temp_dir.meta.num_subdir as i64;
                    sub_file_count = temp_dir.meta.num_files as i64;

                    // root is pushed with parent id 0, store its full scanned path as the name so
                    // loading the snapshot back knows what the root path is (linux root name is only last part)
                    name = if real_parent_id == 0 {
                        &selected_disk
                    } else {
                        &temp_dir.name
                    };

                    for file in temp_dir.files.values() {
                        stack.push((Node::File(file), id));
                    }
                    for subdir in temp_dir.subdirs.values() {
                        stack.push((Node::Dir(subdir), id));
                    }
                }
            }

            // param count has to match the insert statement
            if store_names_flag {
                stmt.execute(params![
                    id,
                    size,
                    dir_flag,
                    sub_folder_count,
                    sub_file_count,
                    real_parent_id,
                    name
                ])?;
            } else {
                stmt.execute(params![
                    id,
                    size,
                    dir_flag,
                    sub_folder_count,
                    sub_file_count,
                    real_parent_id
                ])?;
            }
        }
    }

    temp_transaction.commit()?;

    Ok(())
}

#[tauri::command]
pub fn get_local_snapshot_files(
    state: tauri::State<'_, BackendState>,
) -> Result<Vec<SnapshotDbMeta>, AppError> {
    let temp_data_db_path = state
        .local_appdata_path
        .as_ref()
        .unwrap()
        .join("tempsnapshot");

    let mut vec_file_names = Vec::new();

    for entry in fs::read_dir(&temp_data_db_path)? {
        let entry = entry?; // entry is a Result
        let path = entry.path();

        if path.is_file() {
            let file_path_name = path
                .file_stem()
                .ok_or(AppError::CustomError(
                    "Path failed to get file stem".to_string(),
                ))?
                .to_string_lossy()
                .to_string(); // file stem removes the file extension

            vec_file_names.push(parse_snapshot_file_name(&file_path_name)?);
        }
    }

    return Ok(vec_file_names);
}

// For this func it should given a path name return the snapshot db file object
fn parse_snapshot_file_name(path: &String) -> Result<SnapshotDbMeta, AppError> {
    let path_segmented: Vec<&str> = path.split("_").collect();

    if path_segmented.len() != 3 {
        return Err(AppError::GeneralLogicalErr(
            "Invalid formatted snapshot file found in app local storage. Restart App.".to_string(),
        ));
    }

    if let [drive_name, date, size] = path_segmented.as_slice() {
        // naivedatetime parse from str should turn somethin like 20261220HHMM to a string
        let snapshot_meta = SnapshotDbMeta {
            drive_letter: drive_name.to_string(),
            date_time: NaiveDateTime::parse_from_str(date, "%Y%m%d%H%M")?.to_string(),
            date_sort_key: date.parse::<u64>()?,
            size: size.parse::<u64>()?,
        };

        return Ok(snapshot_meta);
    } else {
        return Err(AppError::GeneralLogicalErr(
            "Cannot parse malformed snapshot filename. Restart application".to_string(),
        ));
    };
}

#[tauri::command]
pub fn delete_snapshot_file(
    selected_row_file_name: String,
    state: tauri::State<'_, BackendState>,
) -> Result<bool, AppError> {
    let prev_data_db_path: std::path::PathBuf = state
        .local_appdata_path
        .as_ref()
        .unwrap()
        .join("tempsnapshot")
        .join(format!("{}.db", selected_row_file_name));

    fs::remove_file(prev_data_db_path)?;

    // Using fs delete also catch the error for that if needed on the passed in path (such as if X does not exist)

    Ok(true)
}

// pub fn get_path_historical_data(
//     root_path: String,
//     absolute_path: String,
//     state: tauri::State<'_, BackendState>,
// ) -> Result<Vec<(String, i64)>, AppError> {
//     let prev_data_db_path: std::path::PathBuf = state
//         .local_appdata_path
//         .as_ref()
//         .unwrap()
//         .join("tempsnapshot");

//     let cleaned_name = clean_disk_name(&root_path)?;
//     let id = hash_path_id(&absolute_path);

//     let mut data_vec: Vec<(String, i64)> = Vec::new();

//     for entry in fs::read_dir(&prev_data_db_path)? {
//         let entry_result = entry?;
//         let path = entry_result.path(); // abs path of each db file
//         let file_path_name = path
//             .file_stem()
//             .ok_or(AppError::CustomError(
//                 "Path failed to get file stem".to_string(),
//             ))?
//             .to_string_lossy()
//             .to_string();

//         let path_segmented: Vec<&str> = file_path_name.split('_').collect();

//         if let [drive_name, date, size] = path_segmented.as_slice() {
//             if *drive_name == cleaned_name {
//                 if let Ok(temp_states) = query_stats_from_id_utility(id, &path) {
//                     let parsed_date = NaiveDateTime::parse_from_str(date, "%Y%m%d%H%M")?;
//                     data_vec.push((
//                         // 2026-03-18 format
//                         parsed_date.format("%Y-%m-%d").to_string(),
//                         temp_states.size,
//                     ));
//                 }
//             }
//         } else {
//             return Err(AppError::GeneralLogicalErr(
//                 "Cannot parse malformed snapshot filename. Restart application".to_string(),
//             ));
//         }
//     }

//     data_vec.sort_by_key(|tuple| tuple.0.clone());

//     return Ok(data_vec);
// }


// This approach in some cases might be wastefully slow worse than the old solution
// at scale if user has 1000 then they wil need to wait about 1 second aroud to get the data back
// in the future maybe can think of optimize
#[tauri::command]
pub fn get_path_historical_data(
    root_path: String,
    absolute_path: String,
    state: tauri::State<'_, BackendState>,
) -> Result<Vec<(String, i64)>, AppError> {
    let prev_data_db_path: std::path::PathBuf = state
        .local_appdata_path
        .as_ref()
        .unwrap()
        .join("tempsnapshot");

    let id = hash_path_id(&absolute_path);

    let mut data_vec: Vec<(String, i64)> = Vec::new();

    for entry in fs::read_dir(&prev_data_db_path)? {
        let entry_result = entry?;
        let path = entry_result.path(); // abs path of each db file
        let file_path_name = path
            .file_stem()
            .ok_or(AppError::CustomError(
                "Path failed to get file stem".to_string(),
            ))?
            .to_string_lossy()
            .to_string();

        let path_segmented: Vec<&str> = file_path_name.split('_').collect();

        if let [_drive_name, date, _size] = path_segmented.as_slice() {
            if let Ok(temp_states) = query_stats_from_id_utility(id, &path) {
                let parsed_date = NaiveDateTime::parse_from_str(date, "%Y%m%d%H%M")?;
                data_vec.push((
                    // 2026-03-18 format
                    parsed_date.format("%Y-%m-%d").to_string(),
                    temp_states.size,
                ));
            }
        } else {
            // Put your error handling back here for malformed .db filenames
            return Err(AppError::GeneralLogicalErr(
                "Cannot parse malformed snapshot filename. Restart application".to_string(),
            ));
        }
    }

    data_vec.sort_by_key(|tuple| tuple.0.clone());

    return Ok(data_vec);
}


// Loads a whole snapshot db file into the backend memory state (same spot disk_scan puts its tree)
// so the frontend can view it like a normal scan without rescanning, there is nothing to compare to
// so frontend uses the no diff requests for it
#[tauri::command]
pub async fn load_snapshot_from_memory(
    state: tauri::State<'_, BackendState>,
    snapshot_file: String,
) -> Result<model::DirView, AppError> {
    // receive the selected snapshot to load
    // have a function that makes 1 sql query and loads everyting into memory all of the rows
    // find the root row
    // do implicit bfs over implicit list

    // basically for root searchh which ones have parent id that is the root id, since we dont store directly for each parent
    // what the children id is and we want quick access we woul dneed to take all of those rows and aggregate into hashmap
    // where the key is parent id and vlaue is list of childnre with that parent id so lookup can be quick
    // for each child tha thas that parent id also push its stuff into the bfs mock queue


    // during the process make nested structs as you go top to bottom
    // at thhe end set it to backend store
    // frontend can connect decently seamlessly I believe

    let snapshot_db_path: std::path::PathBuf = state
        .local_appdata_path
        .as_ref()
        .unwrap()
        .join("tempsnapshot")
        .join(format!("{}.db", snapshot_file));

    if !snapshot_db_path.exists() {
        return Err(AppError::GeneralLogicalErr(format!(
            "Snapshot file {} does not exist in local storage",
            snapshot_file
        )));
    }

    let conn = Connection::open(&snapshot_db_path)?;

    let name_column_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info('snapshot') WHERE name == 'name'",
        [],
        |row| row.get(0),
    )?;

    if name_column_count == 0 {
        return Err(AppError::DatabaseGeneralErr(
            "Selected snapshot was saved without entry names so it cannot be loaded. Save a new snapshot with Store Names checked to load it."
                .to_string(),
        ));
    }

    // 1 sql query that loads all of the rows into memory
    let mut stmt = conn.prepare(
        "SELECT id, size, dir_flag, sub_folder_count, sub_file_count, parent_id, name FROM snapshot",
    )?;
    let mut rows = stmt.query([])?;

    // db only stores each entry's parent id not each parent's children so for quick lookup aggregate
    // all the rows into a hashmap where key is parent id and value is list of children with that parent id
    let mut children_ht: HashMap<i64, Vec<SnapshotTreeRecord>> = HashMap::new();
    let mut root_record: Option<SnapshotTreeRecord> = None;

    while let Some(row) = rows.next()? {
        let entry = SnapshotTreeRecord {
            id: row.get(0)?,
            size: row.get(1)?,
            dir_flag: row.get(2)?,
            sub_folder_count: row.get(3)?,
            sub_file_count: row.get(4)?,
            parent_id: row.get(5)?,
            name: row.get(6)?,
        };

        if entry.parent_id == 0 {
            root_record = Some(entry); // root is written with parent id 0
        } else {
            children_ht.entry(entry.parent_id).or_default().push(entry);
        }
    }

    let root_record = root_record.ok_or(AppError::DatabaseGeneralErr(
        "Selected snapshot has no root entry".to_string(),
    ))?;

    // bfs from the root for the top to bottom order of the dirs
    let mut bfs_order: Vec<i64> = Vec::new();
    let mut queue: VecDeque<i64> = VecDeque::new();
    queue.push_back(root_record.id);

    while let Some(dir_id) = queue.pop_front() {
        bfs_order.push(dir_id);

        if let Some(children) = children_ht.get(&dir_id) {
            for child in children {
                if child.dir_flag {
                    queue.push_back(child.id);
                }
            }
        }
    }

    // A Dir owns its children so a child has to be fully made before it can move into its parent
    // thus the nested structs are made bottom to top (reverse bfs order), similar to naive_scan.
    // This holds the finished (subdirs, files) of a processed dir until its parent takes them
    let mut finished_children: HashMap<i64, (HashMap<String, model::Dir>, HashMap<String, model::File>)> =
        HashMap::new();

    for dir_id in bfs_order.iter().rev() {
        let mut subdirs: HashMap<String, model::Dir> = HashMap::new();
        let mut files: HashMap<String, model::File> = HashMap::new();

        for child in children_ht.remove(dir_id).unwrap_or_default() {
            if child.dir_flag {
                // subdirs are further down the bfs order so they were already processed
                let (child_subdirs, child_files) =
                    finished_children.remove(&child.id).unwrap_or_default();
                let child_dir = child.into_dir(child_subdirs, child_files);
                subdirs.insert(child_dir.name.clone(), child_dir);
            } else {
                let child_file = child.into_file();
                files.insert(child_file.name.clone(), child_file);
            }
        }

        finished_children.insert(*dir_id, (subdirs, files));
    }

    let (root_subdirs, root_files) = finished_children
        .remove(&root_record.id)
        .unwrap_or_default();
    let root = root_record.into_dir(root_subdirs, root_files);

    let root_view = root.to_dir_view_unexpanded_no_diff();

    // set loaded bes into the current be state var
    let mut file_tree = state.file_tree.lock().unwrap();
    *file_tree = Some(root);

    Ok(root_view)
}
