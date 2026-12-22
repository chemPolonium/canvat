//! Native Windows open/save file and folder dialogs (feature `window`,
//! Windows).
//!
//! [`OpenFileDialog`] / [`SaveFileDialog`] are thin modal wrappers around
//! `GetOpenFileNameW` / `GetSaveFileNameW` with no extra dependencies;
//! [`SelectFolderDialog`] uses the Windows `IFileOpenDialog` shell item dialog
//! with `FOS_PICKFOLDERS` / `FOS_FORCEFILESYSTEM` (and `FOS_PATHMUSTEXIST` by
//! default). Pass [`Context::raw_window_handle`](crate::Context::raw_window_handle)
//! as the owner so the dialog disables the parent window, keeps it repainting
//! through the system modal loop, and restores focus when closed. Cancelling
//! returns `Ok(None)`.

use std::ffi::OsString;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};

const OFN_ALLOWMULTISELECT: u32 = 0x0000_0200;
const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
const OFN_HIDEREADONLY: u32 = 0x0000_0004;
const OFN_EXPLORER: u32 = 0x0008_0000;

/// One filter entry (`ARXML (*.arxml)`) in a file dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDialogFilter {
    /// Human-readable filter label shown in the dialog's type dropdown.
    pub name: String,
    /// Glob patterns such as `*.arxml` or `*.xml`.
    pub patterns: Vec<String>,
}

impl FileDialogFilter {
    /// Create a filter with a name and a single pattern (may contain `;`).
    pub fn new(name: impl Into<String>, pattern: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            patterns: vec![pattern.into()],
        }
    }

    /// Create a filter with multiple patterns.
    pub fn patterns<I, S>(name: impl Into<String>, patterns: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let patterns: Vec<String> = patterns.into_iter().map(Into::into).collect();
        Self {
            name: name.into(),
            patterns: if patterns.is_empty() {
                vec!["*.*".into()]
            } else {
                patterns
            },
        }
    }
}

/// Modal "Open file(s)" dialog configuration.
#[derive(Clone, Debug, Default)]
pub struct OpenFileDialog {
    /// Dialog title.
    pub title: String,
    /// File type filters (first filter is selected initially).
    pub filters: Vec<FileDialogFilter>,
    /// Initial directory.
    pub initial_dir: Option<PathBuf>,
    /// Initially suggested file name.
    pub initial_file: Option<String>,
    /// Allow selecting multiple files.
    pub multiple: bool,
    /// Require the selected file to exist (default `true`).
    pub must_exist: bool,
}

impl OpenFileDialog {
    /// Create a dialog with `must_exist = true`.
    pub fn new() -> Self {
        Self {
            must_exist: true,
            ..Self::default()
        }
    }

    /// Set the dialog title.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Add a filter entry.
    pub fn filter(mut self, name: impl Into<String>, pattern: impl Into<String>) -> Self {
        self.filters.push(FileDialogFilter::new(name, pattern));
        self
    }

    /// Replace filters.
    pub fn filters(mut self, filters: Vec<FileDialogFilter>) -> Self {
        self.filters = filters;
        self
    }

    /// Set the initial directory.
    pub fn initial_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.initial_dir = Some(dir.into());
        self
    }

    /// Set the initial file name.
    pub fn initial_file(mut self, file: impl Into<String>) -> Self {
        self.initial_file = Some(file.into());
        self
    }

    /// Allow multiple selection.
    pub fn multiple(mut self, multiple: bool) -> Self {
        self.multiple = multiple;
        self
    }

    /// Require the selected file to exist.
    pub fn must_exist(mut self, must_exist: bool) -> Self {
        self.must_exist = must_exist;
        self
    }

    /// Show the dialog. Returns `Ok(None)` when cancelled, or the selected
    /// path(s) otherwise. `owner` should be
    /// [`Context::raw_window_handle`](crate::Context::raw_window_handle).
    pub fn show(&self, owner: Option<usize>) -> crate::Result<Option<Vec<PathBuf>>> {
        unsafe { show_open_impl(owner, self) }
    }
}

/// Modal "Save file" dialog configuration.
#[derive(Clone, Debug, Default)]
pub struct SaveFileDialog {
    /// Dialog title.
    pub title: String,
    /// File type filters (first filter is selected initially).
    pub filters: Vec<FileDialogFilter>,
    /// Initial directory.
    pub initial_dir: Option<PathBuf>,
    /// Suggested file name.
    pub initial_file: Option<String>,
    /// Default extension appended when omitted (for example `"arxml"`).
    pub default_extension: Option<String>,
    /// Prompt before overwriting an existing file (default `true`).
    pub overwrite_prompt: bool,
}

impl SaveFileDialog {
    /// Create a save dialog with overwrite confirmation enabled.
    pub fn new() -> Self {
        Self {
            overwrite_prompt: true,
            ..Self::default()
        }
    }

    /// Set the dialog title.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Add a filter entry.
    pub fn filter(mut self, name: impl Into<String>, pattern: impl Into<String>) -> Self {
        self.filters.push(FileDialogFilter::new(name, pattern));
        self
    }

    /// Replace filters.
    pub fn filters(mut self, filters: Vec<FileDialogFilter>) -> Self {
        self.filters = filters;
        self
    }

    /// Set the initial directory.
    pub fn initial_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.initial_dir = Some(dir.into());
        self
    }

    /// Set the suggested file name.
    pub fn initial_file(mut self, file: impl Into<String>) -> Self {
        self.initial_file = Some(file.into());
        self
    }

    /// Set the default extension.
    pub fn default_extension(mut self, ext: impl Into<String>) -> Self {
        self.default_extension = Some(ext.into());
        self
    }

    /// Enable or disable overwrite confirmation.
    pub fn overwrite_prompt(mut self, enabled: bool) -> Self {
        self.overwrite_prompt = enabled;
        self
    }

    /// Show the dialog. Returns `Ok(None)` when cancelled.
    pub fn show(&self, owner: Option<usize>) -> crate::Result<Option<PathBuf>> {
        unsafe { show_save_impl(owner, self) }
    }
}

/// Modal "Select folder" dialog configuration.
///
/// Uses the Windows shell item dialog (`IFileOpenDialog` with
/// `FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM`) so the user selects a real
/// filesystem folder. `must_exist` defaults to `true` and sets
/// `FOS_PATHMUSTEXIST`; set it to `false` to allow entering a path that does
/// not exist yet (subject to the system dialog's own validation). Cancelling
/// returns `Ok(None)`.
#[derive(Clone, Debug)]
pub struct SelectFolderDialog {
    /// Dialog title.
    pub title: String,
    /// Initial directory shown when the dialog opens.
    pub initial_dir: Option<PathBuf>,
    /// Require the selected folder path to exist (default `true`).
    pub must_exist: bool,
}

impl Default for SelectFolderDialog {
    fn default() -> Self {
        Self {
            title: String::new(),
            initial_dir: None,
            must_exist: true,
        }
    }
}

impl SelectFolderDialog {
    /// Create a folder dialog with `must_exist = true`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the dialog title.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Set the initial directory.
    pub fn initial_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.initial_dir = Some(dir.into());
        self
    }

    /// Require the selected folder path to exist.
    pub fn must_exist(mut self, must_exist: bool) -> Self {
        self.must_exist = must_exist;
        self
    }

    /// Show the folder dialog. Returns `Ok(None)` when cancelled, or the
    /// selected filesystem folder path otherwise. `owner` should be
    /// [`Context::raw_window_handle`](crate::Context::raw_window_handle).
    pub fn show(&self, owner: Option<usize>) -> crate::Result<Option<PathBuf>> {
        unsafe { show_folder_impl(owner, self) }
    }
}

#[repr(C)]
struct OpenFileNameW {
    l_struct_size: u32,
    hwnd_owner: HWND,
    h_instance: HINSTANCE,
    lpstr_filter: *const u16,
    lpstr_custom_filter: *mut u16,
    n_max_cust_filter: u32,
    n_filter_index: u32,
    lpstr_file: *mut u16,
    n_max_file: u32,
    lpstr_file_title: *mut u16,
    n_max_file_title: u32,
    lpstr_initial_dir: *const u16,
    lpstr_title: *const u16,
    flags: u32,
    n_file_offset: u16,
    n_file_extension: u16,
    lpstr_def_ext: *const u16,
    l_cust_data: LPARAM,
    lpfn_hook: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
    lp_template_name: *const u16,
    pv_reserved: *mut core::ffi::c_void,
    dw_reserved: u32,
    flags_ex: u32,
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
    fn GetSaveFileNameW(ofn: *mut OpenFileNameW) -> i32;
    fn CommDlgExtendedError() -> u32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn path_from_wide(units: &[u16]) -> PathBuf {
    PathBuf::from(OsString::from_wide(units))
}

fn build_filter(filters: &[FileDialogFilter]) -> Vec<u16> {
    if filters.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for filter in filters {
        out.extend(filter.name.encode_utf16());
        out.push(0);
        let patterns = if filter.patterns.is_empty() {
            "*.*".to_string()
        } else {
            filter.patterns.join(";")
        };
        out.extend(patterns.encode_utf16());
        out.push(0);
    }
    out.push(0);
    out
}

/// Parse the buffer filled by `GetOpenFileNameW` (single full path or
/// directory + file names for multi-select).
fn parse_open_results(buf: &[u16]) -> Vec<PathBuf> {
    let first_end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if first_end == 0 {
        return Vec::new();
    }
    let first = path_from_wide(&buf[..first_end]);
    let mut parts = Vec::new();
    let mut pos = first_end + 1;
    while pos < buf.len() {
        let Some(rel) = buf[pos..].iter().position(|&c| c == 0) else {
            break;
        };
        if rel == 0 {
            break;
        }
        parts.push(path_from_wide(&buf[pos..pos + rel]));
        pos += rel + 1;
    }
    if parts.is_empty() {
        vec![first]
    } else {
        parts.into_iter().map(|p| first.join(p)).collect()
    }
}

fn dialog_error() -> crate::Error {
    let code = unsafe { CommDlgExtendedError() };
    format!("file dialog failed (CommDlgExtendedError=0x{code:08X})").into()
}

unsafe fn show_open_impl(
    owner: Option<usize>,
    dialog: &OpenFileDialog,
) -> crate::Result<Option<Vec<PathBuf>>> {
    const BUF_LEN: usize = 32768;
    let mut file_buf = vec![0u16; BUF_LEN];
    if let Some(initial) = &dialog.initial_file {
        let units: Vec<u16> = initial.encode_utf16().collect();
        let n = units.len().min(BUF_LEN - 1);
        file_buf[..n].copy_from_slice(&units[..n]);
    }
    let filter = build_filter(&dialog.filters);
    let title = wide(&dialog.title);
    let initial_dir = dialog
        .initial_dir
        .as_deref()
        .map(wide_path)
        .unwrap_or_default();
    let mut flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_PATHMUSTEXIST;
    if dialog.multiple {
        flags |= OFN_ALLOWMULTISELECT;
    }
    if dialog.must_exist {
        flags |= OFN_FILEMUSTEXIST;
    }
    let mut ofn = OpenFileNameW {
        l_struct_size: size_of::<OpenFileNameW>() as u32,
        hwnd_owner: owner.unwrap_or(0) as HWND,
        h_instance: std::ptr::null_mut(),
        lpstr_filter: if filter.is_empty() {
            std::ptr::null()
        } else {
            filter.as_ptr()
        },
        lpstr_custom_filter: std::ptr::null_mut(),
        n_max_cust_filter: 0,
        n_filter_index: 1,
        lpstr_file: file_buf.as_mut_ptr(),
        n_max_file: BUF_LEN as u32,
        lpstr_file_title: std::ptr::null_mut(),
        n_max_file_title: 0,
        lpstr_initial_dir: if initial_dir.is_empty() {
            std::ptr::null()
        } else {
            initial_dir.as_ptr()
        },
        lpstr_title: if title.len() <= 1 {
            std::ptr::null()
        } else {
            title.as_ptr()
        },
        flags,
        n_file_offset: 0,
        n_file_extension: 0,
        lpstr_def_ext: std::ptr::null(),
        l_cust_data: 0,
        lpfn_hook: None,
        lp_template_name: std::ptr::null(),
        pv_reserved: std::ptr::null_mut(),
        dw_reserved: 0,
        flags_ex: 0,
    };
    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok == 0 {
        let code = unsafe { CommDlgExtendedError() };
        if code == 0 {
            return Ok(None);
        }
        return Err(dialog_error());
    }
    let paths = parse_open_results(&file_buf);
    if paths.is_empty() {
        Ok(None)
    } else {
        Ok(Some(paths))
    }
}

unsafe fn show_save_impl(
    owner: Option<usize>,
    dialog: &SaveFileDialog,
) -> crate::Result<Option<PathBuf>> {
    const BUF_LEN: usize = 4096;
    let mut file_buf = vec![0u16; BUF_LEN];
    if let Some(initial) = &dialog.initial_file {
        let units: Vec<u16> = initial.encode_utf16().collect();
        let n = units.len().min(BUF_LEN - 1);
        file_buf[..n].copy_from_slice(&units[..n]);
    }
    let filter = build_filter(&dialog.filters);
    let title = wide(&dialog.title);
    let initial_dir = dialog
        .initial_dir
        .as_deref()
        .map(wide_path)
        .unwrap_or_default();
    let def_ext = wide(
        dialog
            .default_extension
            .as_deref()
            .unwrap_or("")
            .trim_start_matches('.'),
    );
    let mut flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_PATHMUSTEXIST;
    if dialog.overwrite_prompt {
        flags |= OFN_OVERWRITEPROMPT;
    }
    let mut ofn = OpenFileNameW {
        l_struct_size: size_of::<OpenFileNameW>() as u32,
        hwnd_owner: owner.unwrap_or(0) as HWND,
        h_instance: std::ptr::null_mut(),
        lpstr_filter: if filter.is_empty() {
            std::ptr::null()
        } else {
            filter.as_ptr()
        },
        lpstr_custom_filter: std::ptr::null_mut(),
        n_max_cust_filter: 0,
        n_filter_index: 1,
        lpstr_file: file_buf.as_mut_ptr(),
        n_max_file: BUF_LEN as u32,
        lpstr_file_title: std::ptr::null_mut(),
        n_max_file_title: 0,
        lpstr_initial_dir: if initial_dir.is_empty() {
            std::ptr::null()
        } else {
            initial_dir.as_ptr()
        },
        lpstr_title: if title.len() <= 1 {
            std::ptr::null()
        } else {
            title.as_ptr()
        },
        flags,
        n_file_offset: 0,
        n_file_extension: 0,
        lpstr_def_ext: if def_ext.len() <= 1 {
            std::ptr::null()
        } else {
            def_ext.as_ptr()
        },
        l_cust_data: 0,
        lpfn_hook: None,
        lp_template_name: std::ptr::null(),
        pv_reserved: std::ptr::null_mut(),
        dw_reserved: 0,
        flags_ex: 0,
    };
    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    if ok == 0 {
        let code = unsafe { CommDlgExtendedError() };
        if code == 0 {
            return Ok(None);
        }
        return Err(dialog_error());
    }
    let end = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
    if end == 0 {
        Ok(None)
    } else {
        Ok(Some(path_from_wide(&file_buf[..end])))
    }
}

fn folder_options(must_exist: bool) -> windows::Win32::UI::Shell::FILEOPENDIALOGOPTIONS {
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    };
    let mut options = FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR;
    if must_exist {
        options |= FOS_PATHMUSTEXIST;
    }
    options
}

struct ComInitGuard {
    uninit: bool,
}

impl Drop for ComInitGuard {
    fn drop(&mut self) {
        if self.uninit {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

unsafe fn pwstr_to_path(p: windows::core::PWSTR) -> PathBuf {
    if p.0.is_null() {
        return PathBuf::new();
    }
    let mut len = 0usize;
    while unsafe { *p.0.add(len) } != 0 {
        len += 1;
    }
    let units = unsafe { std::slice::from_raw_parts(p.0, len) };
    PathBuf::from(OsString::from_wide(units))
}

unsafe fn show_folder_impl(
    owner: Option<usize>,
    dialog: &SelectFolderDialog,
) -> crate::Result<Option<PathBuf>> {
    use windows::Win32::Foundation::HWND as WinHwnd;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
        CoInitializeEx, CoTaskMemFree, IBindCtx,
    };
    use windows::Win32::UI::Shell::{
        FOS_PATHMUSTEXIST, FileOpenDialog, IFileOpenDialog, IShellItem,
        SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    use windows::core::{HRESULT, PCWSTR};

    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let _com = ComInitGuard { uninit: hr.is_ok() };

    let folder_dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL) }
            .map_err(|e| format!("select folder dialog failed to create: {}", e.message()))?;

    let current = unsafe { folder_dialog.GetOptions() }.map_err(|e| {
        format!(
            "select folder dialog failed to read options: {}",
            e.message()
        )
    })?;
    let options = (current & !FOS_PATHMUSTEXIST) | folder_options(dialog.must_exist);
    unsafe { folder_dialog.SetOptions(options) }.map_err(|e| {
        format!(
            "select folder dialog failed to set options: {}",
            e.message()
        )
    })?;

    if !dialog.title.is_empty() {
        let title = wide(&dialog.title);
        unsafe { folder_dialog.SetTitle(PCWSTR(title.as_ptr())) }
            .map_err(|e| format!("select folder dialog failed to set title: {}", e.message()))?;
    }
    if let Some(dir) = &dialog.initial_dir {
        let initial = wide_path(dir);
        if let Ok(item) = unsafe {
            SHCreateItemFromParsingName::<_, _, IShellItem>(
                PCWSTR(initial.as_ptr()),
                None::<&IBindCtx>,
            )
        } {
            let _ = unsafe { folder_dialog.SetFolder(&item) };
        }
    }

    let hwnd = WinHwnd(owner.unwrap_or(0) as *mut core::ffi::c_void);
    match unsafe { folder_dialog.Show(hwnd) } {
        Ok(()) => {}
        Err(err) if err.code() == HRESULT::from_win32(1223) => return Ok(None),
        Err(err) => {
            return Err(format!("select folder dialog failed: {}", err.message()).into());
        }
    }

    let item = unsafe { folder_dialog.GetResult() }.map_err(|e| {
        format!(
            "select folder dialog failed to read result: {}",
            e.message()
        )
    })?;
    let raw = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }
        .map_err(|e| format!("select folder dialog failed to read path: {}", e.message()))?;
    let path = unsafe { pwstr_to_path(raw) };
    unsafe { CoTaskMemFree(Some(raw.0 as *const core::ffi::c_void)) };
    if path.as_os_str().is_empty() {
        Ok(None)
    } else {
        Ok(Some(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_encoding_uses_double_nul_terminators() {
        let wide = build_filter(&[
            FileDialogFilter::new("ARXML", "*.arxml"),
            FileDialogFilter::patterns("Matrix", ["*.arxml", "*.xml"]),
        ]);
        let s: Vec<u16> = "ARXML\0*.arxml\0Matrix\0*.arxml;*.xml\0\0"
            .encode_utf16()
            .collect();
        assert_eq!(wide, s);
        assert!(build_filter(&[]).is_empty());
    }

    #[test]
    fn open_result_parses_single_and_multi_selection() {
        let single: Vec<u16> = "C:\\work\\matrix.arxml\0\0".encode_utf16().collect();
        assert_eq!(
            parse_open_results(&single),
            vec![PathBuf::from("C:\\work\\matrix.arxml")]
        );

        let multi: Vec<u16> = "C:\\work\0a.arxml\0b.arxml\0\0".encode_utf16().collect();
        assert_eq!(
            parse_open_results(&multi),
            vec![
                PathBuf::from("C:\\work").join("a.arxml"),
                PathBuf::from("C:\\work").join("b.arxml"),
            ]
        );
    }

    #[test]
    fn select_folder_dialog_builder_and_defaults() {
        let default = SelectFolderDialog::default();
        assert_eq!(default.title, "");
        assert_eq!(default.initial_dir, None);
        assert!(default.must_exist);
        assert!(SelectFolderDialog::new().must_exist);

        let dialog = SelectFolderDialog::new()
            .title("Add folder")
            .initial_dir("C:\\work")
            .must_exist(false);
        assert_eq!(dialog.title, "Add folder");
        assert_eq!(dialog.initial_dir, Some(PathBuf::from("C:\\work")));
        assert!(!dialog.must_exist);
    }

    #[test]
    fn select_folder_dialog_options_and_pwstr_path() {
        use windows::Win32::UI::Shell::{
            FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
        };
        let with_existing = folder_options(true);
        assert!(with_existing.contains(FOS_PICKFOLDERS));
        assert!(with_existing.contains(FOS_FORCEFILESYSTEM));
        assert!(with_existing.contains(FOS_NOCHANGEDIR));
        assert!(with_existing.contains(FOS_PATHMUSTEXIST));
        let without_existing = folder_options(false);
        assert!(without_existing.contains(FOS_PICKFOLDERS));
        assert!(without_existing.contains(FOS_FORCEFILESYSTEM));
        assert!(!without_existing.contains(FOS_PATHMUSTEXIST));

        let mut wide: Vec<u16> = "C:\\work\\folders\0".encode_utf16().collect();
        let pw = windows::core::PWSTR(wide.as_mut_ptr());
        assert_eq!(
            unsafe { pwstr_to_path(pw) },
            PathBuf::from("C:\\work\\folders")
        );
        assert_eq!(
            unsafe { pwstr_to_path(windows::core::PWSTR(std::ptr::null_mut())) },
            PathBuf::new()
        );
    }
}
