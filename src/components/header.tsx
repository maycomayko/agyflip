import type { MouseEvent } from "react";
import { antigravity } from "../client";
import { ago } from "../format";
import { t } from "../i18n";
import type { ClientStatus, Snapshot } from "../types";
import { AgyFlipMark, MoreIcon, RefreshIcon } from "./icons";
import "./header.css";

interface Props {
  snapshot: Snapshot;
  status: ClientStatus;
  onRefresh: () => void;
  onMore: (event: MouseEvent) => void;
}

export function Header({ snapshot, status: clientStatus, onRefresh, onMore }: Props) {
  const { refreshing, refreshedAt, usageEnabled } = snapshot;
  const status = !clientStatus.installed ? "missing" : clientStatus.running ? "running" : "stopped";
  const updated = refreshing
    ? t("header.refreshing")
    : refreshedAt
      ? t("header.updated", { ago: ago(refreshedAt) })
      : null;
  return (
    <header className="panel-header">
      <AgyFlipMark className="brand-mark" width={22} height={22} />
      <div className="brand">
        <div className="brand-name">AgyFlip</div>
        <div className="brand-status">
          <span className={`status-dot status-${status}`} />
          <span className="truncate">
            {t(`status.${status}`, antigravity)}
            {usageEnabled && updated && ` · ${updated}`}
          </span>
        </div>
      </div>
      {usageEnabled && (
        <button
          type="button"
          className={`icon-btn${refreshing ? " spinning" : ""}`}
          aria-label={t("header.refresh")}
          title={t("header.refresh")}
          disabled={refreshing}
          onClick={onRefresh}
        >
          <RefreshIcon />
        </button>
      )}
      <button
        type="button"
        className="icon-btn"
        aria-label={t("header.more")}
        title={t("header.more")}
        onClick={onMore}
      >
        <MoreIcon />
      </button>
    </header>
  );
}
