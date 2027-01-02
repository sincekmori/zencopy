// Opens the installer its first argument names, presses "Next" until it
// closes, and writes each page's controls to the file its second names:
// one line a control, its fields set apart by tabs, in the order Windows
// paints them. A page begins with the window itself, whose class is given as
// "window". Built for Windows and run under Wine by
// scripts/installer-pictures.ts, which reads this.
//
// class, control id, style, x, y, width, height, enabled, checked, text

#include <stdio.h>
#include <windows.h>

// The folder a reader's own installer would show, for a user of a made-up name.
#define INSTALL_DIR L"C:\\Users\\me\\AppData\\Local\\ZenCopy"
#define NEXT 1
#define TIMEOUT_MS 30000

static PROCESS_INFORMATION installer;
static HWND window;
static FILE *out;

static BOOL CALLBACK find_window(HWND hwnd, LPARAM unused) {
  (void)unused;
  DWORD owner;
  GetWindowThreadProcessId(hwnd, &owner);
  if (owner == installer.dwProcessId && IsWindowVisible(hwnd)) window = hwnd;
  return window == NULL;
}

static BOOL CALLBACK write_control(HWND hwnd, LPARAM unused) {
  (void)unused;
  if (!IsWindowVisible(hwnd)) return TRUE;
  wchar_t class[64];
  wchar_t text[2048] = L"";
  char utf8[sizeof text * 2];
  RECT box;
  GetClassNameW(hwnd, class, 64);
  SendMessageW(hwnd, WM_GETTEXT, 2048, (LPARAM)text);
  WideCharToMultiByte(CP_UTF8, 0, text, -1, utf8, sizeof utf8, NULL, NULL);
  GetClientRect(window, &box);
  if (hwnd != window) {
    GetWindowRect(hwnd, &box);
    MapWindowPoints(NULL, window, (POINT *)&box, 2);
  }
  fprintf(out, "%ls\t%d\t%ld\t%ld\t%ld\t%ld\t%ld\t%d\t%d\t",
         hwnd == window ? L"window" : class, GetDlgCtrlID(hwnd),
         GetWindowLongW(hwnd, GWL_STYLE), box.left, box.top, box.right - box.left,
         box.bottom - box.top, IsWindowEnabled(hwnd),
         SendMessageW(hwnd, BM_GETCHECK, 0, 0) == BST_CHECKED);
  for (const char *c = utf8; *c; c++) {
    if (*c == '\n') fputs("\\n", out);
    else if (*c != '\r') fputc(*c == '\t' ? ' ' : *c, out);
  }
  fputc('\n', out);
  return TRUE;
}

// The page's own dialog, inside the window the pages share.
static HWND page(void) { return window ? FindWindowExW(window, NULL, L"#32770", NULL) : NULL; }

// Waits for a page other than `last` whose "Next" can be pressed: the one that
// installs holds it back until it is done. There is none once the installer has
// closed.
static HWND next_page(HWND last) {
  for (int waited = 0; waited < TIMEOUT_MS; waited += 100) {
    if (WaitForSingleObject(installer.hProcess, 0) == WAIT_OBJECT_0) break;
    if (!window) EnumWindows(find_window, 0);
    HWND now = page();
    if (now && now != last && IsWindowVisible(now) && IsWindowEnabled(GetDlgItem(window, NEXT))) {
      Sleep(300);
      return now;
    }
    Sleep(100);
  }
  return NULL;
}

int wmain(int argc, wchar_t **argv) {
  if (argc != 3 || !(out = _wfopen(argv[2], L"wb"))) return 2;
  wchar_t command[1024];
  STARTUPINFOW startup = {.cb = sizeof startup};
  swprintf(command, 1024, L"\"%ls\" /D=" INSTALL_DIR, argv[1]);
  if (!CreateProcessW(NULL, command, NULL, NULL, FALSE, 0, NULL, NULL, &startup, &installer)) return 1;

  HWND shown = NULL;
  while ((shown = next_page(shown))) {
    write_control(window, 0);
    EnumChildWindows(window, write_control, 0);
    PostMessageW(GetDlgItem(window, NEXT), BM_CLICK, 0, 0);
  }
  fclose(out);
  TerminateProcess(installer.hProcess, 0);
  return 0;
}
