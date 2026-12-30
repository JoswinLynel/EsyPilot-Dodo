//! Cells of an open Excel window. Excel shows a value set through UI Automation but never enters it, and it takes no
//! characters sent to its grid, so a cell is filled through the object Excel itself offers for its window (step 7).
//! One cell of the sheet in front, entered as if it had been typed; nothing else of that object is used.
use super::error::ToolError;
use windows::core::{Interface, BSTR, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::{DISP_E_EXCEPTION, HWND, LPARAM, RPC_E_CALL_REJECTED, RPC_E_SERVERCALL_RETRYLATER};
use windows::Win32::System::Com::{IDispatch, DISPATCH_FLAGS, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT, DISPPARAMS};
use windows::Win32::System::Ole::DISPID_PROPERTYPUT;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::AccessibleObjectFromWindow;
use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetClassNameW, IsWindowVisible, OBJID_NATIVEOM};

/// Whether this element is a cell of a sheet: `B2` in a window of Excel.
pub fn is_cell(app: &str, role: &str, name: &str) -> bool {
    let row = name.trim_start_matches(|c: char| c.is_ascii_uppercase());
    let column = name.len() - row.len();
    app.eq_ignore_ascii_case("excel.exe") && role == "data item" && (1..=3).contains(&column) && !row.is_empty() && row.chars().all(|c| c.is_ascii_digit())
}

fn invoke(on: &IDispatch, name: &str, how: DISPATCH_FLAGS, mut args: Vec<VARIANT>) -> Result<VARIANT, ToolError> {
    const ENGLISH: u32 = 0x409; // the names of Excel's properties; what is entered follows the person's own settings
    let failed = |e: windows::core::Error| match e.code() {
        RPC_E_CALL_REJECTED | RPC_E_SERVERCALL_RETRYLATER => ToolError::Failed("Excel is busy. Someone may be typing in a cell, or a dialog is open. Nothing was entered.".into()),
        DISP_E_EXCEPTION => ToolError::Failed("Excel refused this, for example because the sheet is protected. Nothing was entered.".into()),
        c => ToolError::Failed(format!("Excel did not do this ({c})")),
    };
    let wide = HSTRING::from(name);
    let (mut id, mut put, mut out) = (0, DISPID_PROPERTYPUT, VARIANT::default());
    unsafe { on.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(wide.as_ptr()), 1, ENGLISH, &mut id) }.map_err(failed)?;
    let mut p = DISPPARAMS { rgvarg: args.as_mut_ptr(), cArgs: args.len() as u32, ..Default::default() };
    if how == DISPATCH_PROPERTYPUT {
        (p.rgdispidNamedArgs, p.cNamedArgs) = (&mut put, 1);
    }
    unsafe { on.Invoke(id, &GUID::zeroed(), ENGLISH, how, &p, Some(&mut out), None, None) }.map_err(failed)?;
    Ok(out)
}

fn object(v: VARIANT) -> Result<IDispatch, ToolError> {
    IDispatch::try_from(&v).map_err(|_| ToolError::Failed("Excel shows no sheet with cells".into()))
}

/// The grid in this window: the sheet's own child window.
fn grid(window: HWND) -> Option<HWND> {
    unsafe extern "system" fn each(h: HWND, found: LPARAM) -> windows::core::BOOL {
        let mut class = [0u16; 16];
        let n = unsafe { GetClassNameW(h, &mut class) } as usize;
        let is = String::from_utf16_lossy(&class[..n]) == "EXCEL7" && unsafe { IsWindowVisible(h) }.as_bool();
        if is {
            unsafe { *(found.0 as *mut HWND) = h };
        }
        (!is).into()
    }
    let mut found = HWND::default();
    let _ = unsafe { EnumChildWindows(Some(window), Some(each), LPARAM(&mut found as *mut HWND as isize)) };
    (!found.0.is_null()).then_some(found)
}

/// Enters `text` into the cell and returns what the cell then holds: `text` itself if that is what Excel kept.
pub fn enter(window: HWND, cell: &str, text: &str) -> Result<String, ToolError> {
    let grid = grid(window).ok_or(ToolError::Failed("Excel shows no sheet with cells".into()))?;
    let mut raw = std::ptr::null_mut();
    unsafe { AccessibleObjectFromWindow(grid, OBJID_NATIVEOM.0 as u32, &IDispatch::IID, &mut raw) }.map_err(|e| ToolError::Failed(format!("Excel gave no access to its sheet ({})", e.code())))?;
    let view = unsafe { IDispatch::from_raw(raw) };
    let sheet = object(invoke(&view, "ActiveSheet", DISPATCH_PROPERTYGET, vec![])?)?;
    let range = object(invoke(&sheet, "Range", DISPATCH_PROPERTYGET, vec![VARIANT::from(BSTR::from(cell))])?)?;
    invoke(&range, "FormulaLocal", DISPATCH_PROPERTYPUT, vec![VARIANT::from(BSTR::from(text))])?;
    let read = |name| invoke(&range, name, DISPATCH_PROPERTYGET, vec![]).map(|v| BSTR::try_from(&v).unwrap_or_default().to_string());
    let shown = read("Text")?;
    Ok(if shown == text || read("FormulaLocal")? == text { text.into() } else { shown })
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_cells_of_excel_are_cells() {
        let cell = |name| super::is_cell("EXCEL.EXE", "data item", name);
        assert!(cell("B2") && cell("XFD1048576"));
        assert!(!cell("B") && !cell("2") && !cell("") && !cell("B2:C3") && !cell("b2") && !cell("ABCD1"));
        assert!(!super::is_cell("explorer.exe", "data item", "B2") && !super::is_cell("EXCEL.EXE", "edit", "B2"));
    }
}
