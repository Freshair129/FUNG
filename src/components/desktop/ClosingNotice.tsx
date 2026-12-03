import "./ClosingNotice.css";

export function closingNoticeMessage(jobLabel: string): string {
  return `กำลังปิด FUNG · รอ${jobLabel}ให้เสร็จก่อน`;
}

/**
 * Shown while a close waits for a running job (#129). FUNG closes by itself
 * when the job finishes; "ปิดทันที" stops waiting.
 */
export function ClosingNotice({
  jobLabel,
  closingNow,
  error,
  onCloseNow,
}: {
  jobLabel: string;
  closingNow: boolean;
  error: string | null;
  onCloseNow: () => void;
}) {
  return (
    <div className="closing-notice" role="presentation">
      <section className="closing-notice__panel" role="alertdialog" aria-modal="true" aria-labelledby="closing-notice-title">
        <h2 id="closing-notice-title">{closingNoticeMessage(jobLabel)}</h2>
        <p className="closing-notice__muted" role="status" aria-live="polite">
          {closingNow
            ? "กำลังปิดทันที · งานที่ค้างอาจต้องสั่งใหม่ภายหลัง"
            : "FUNG จะปิดเองเมื่องานนี้เสร็จ"}
        </p>
        {error ? <p className="closing-notice__error" role="alert">{error}</p> : null}
        <button type="button" className="closing-notice__button" disabled={closingNow} onClick={onCloseNow}>
          ปิดทันที
        </button>
      </section>
    </div>
  );
}
