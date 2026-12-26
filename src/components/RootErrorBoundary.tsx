import { Component, createRef, type ErrorInfo, type ReactNode } from "react";

export interface RootErrorActions {
  /** Records the failure in the log on disk. */
  report: (details: string) => Promise<void>;
  openLogs: () => Promise<void>;
  closeWindow: () => Promise<void>;
}

interface Props {
  children: ReactNode;
  /** Present in the desktop app, where there is a log folder and a window to close. */
  actions?: RootErrorActions;
}

interface State {
  details: string | null;
  note: string | null;
}

function describe(error: unknown): string {
  if (error instanceof Error) return error.stack?.includes(error.message) ? error.stack : `${error.name}: ${error.message}\n${error.stack ?? ""}`;
  return String(error);
}

/**
 * Without this, one render error leaves an empty, frameless window: nothing to
 * read and no button to close it.
 */
export class RootErrorBoundary extends Component<Props, State> {
  state: State = { details: null, note: null };

  private field = createRef<HTMLTextAreaElement>();

  static getDerivedStateFromError(error: unknown): State {
    return { details: describe(error), note: null };
  }

  componentDidCatch(error: unknown, info: ErrorInfo) {
    const details = `${describe(error)}\n${info.componentStack ?? ""}`;
    this.setState({ details });
    // The screen must not depend on the log being writable.
    void this.props.actions?.report(details).catch(() => undefined);
  }

  private copy = async () => {
    let copied = false;
    try {
      await navigator.clipboard.writeText(this.state.details ?? "");
      copied = true;
    } catch {
      // WebView2 can refuse the async clipboard and still take this command.
      this.field.current?.select();
      copied = document.execCommand("copy");
    }
    this.setState({ note: copied ? "คัดลอกแล้ว" : "คัดลอกอัตโนมัติไม่ได้ เลือกข้อความในกล่องแล้วกด Ctrl+C" });
  };

  private run = (action: () => Promise<void>, failure: string) => () => {
    action().catch(() => this.setState({ note: failure }));
  };

  render() {
    const { details, note } = this.state;
    if (details === null) return this.props.children;
    const { actions } = this.props;
    return (
      <div className="root-error" data-fung-root="true" data-theme="system" role="alert" data-tauri-drag-region>
        <h1>หน้าจอนี้ทำงานผิดพลาด</h1>
        <p>ข้อมูลที่บันทึกลงเครื่องแล้วไม่ถูกลบ โหลดหน้าใหม่เพื่อลองอีกครั้ง</p>
        {actions && <p>ถ้ากำลังอัดเสียงอยู่ ให้กด “ปิดแอป” FUNG จะถามก่อนหยุดบันทึก</p>}
        <textarea ref={this.field} readOnly value={details} aria-label="รายละเอียดข้อผิดพลาด" onFocus={(event) => event.currentTarget.select()} />
        <div className="root-error__actions">
          <button type="button" onClick={() => window.location.reload()}>โหลดหน้าใหม่</button>
          <button type="button" onClick={() => void this.copy()}>คัดลอกรายละเอียด</button>
          {actions && (
            <>
              <button type="button" onClick={this.run(actions.openLogs, "เปิดโฟลเดอร์ไม่สำเร็จ")}>เปิดโฟลเดอร์บันทึก</button>
              <button type="button" onClick={this.run(actions.closeWindow, "ปิดไม่สำเร็จ กด Alt+F4")}>ปิดแอป</button>
            </>
          )}
        </div>
        <p role="status">{note}</p>
      </div>
    );
  }
}
