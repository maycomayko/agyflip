import { useEffect, useRef } from "react";
import { t } from "../i18n";
import type { UpdateInfo } from "../types";
import { Sheet, SheetActions } from "./sheet";
import "./update-sheet.css";

export function UpdateSheet({
  update,
  currentVersion,
  onConfirm,
  onCancel,
}: {
  update: UpdateInfo;
  currentVersion: string;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const primary = useRef<HTMLButtonElement>(null);
  useEffect(() => primary.current?.focus(), []);
  return (
    <Sheet onDismiss={onCancel} onConfirm={onConfirm}>
      <h2>{t("update.title", { version: update.version })}</h2>
      <p className="sheet-note">
        {currentVersion} → {update.version}
      </p>
      {update.notes && (
        // biome-ignore lint/a11y/noNoninteractiveTabindex: Keyboard users need to focus and scroll long notes.
        <section className="update-notes" aria-label={t("update.notes")} tabIndex={0}>
          {update.notes}
        </section>
      )}
      <p>{t("update.body")}</p>
      <SheetActions>
        <button type="button" className="btn" onClick={onCancel}>
          {t("update.later")}
        </button>
        <button type="button" className="btn btn-primary" ref={primary} onClick={onConfirm}>
          {t("update.action")}
        </button>
      </SheetActions>
    </Sheet>
  );
}
