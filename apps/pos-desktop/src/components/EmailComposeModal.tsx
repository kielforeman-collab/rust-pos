// In-app email compose (Wave 8 #19): opened from the invoice
// and customer/statement screens. Queueing writes a sent-log
// row server-side and attempts the send immediately when
// SMTP is configured; the status shown afterwards is the
// row's real status — `sent` only when the transport
// accepted it, `queued` with the reason when no SMTP is set
// up yet, `failed` with the server's reason. Nothing here
// claims a delivery that did not happen.

import { useCallback, useEffect, useRef, useState } from 'react'
import {
  listEmailLog,
  queueEmail,
  sendQueuedEmailLog,
} from '../backofficeApi'
import type { EmailLogEntry } from '../backofficeTypes'

export interface EmailComposeInitial {
  /** Email on file, prefilled; staff can override it. */
  recipient: string
  subject: string
  body: string
  customerId?: string | null
  transactionId?: string | null
  attachmentType: 'invoice' | 'statement' | 'none'
  /** Invoice doc number, or statement period YYYY-MM. */
  attachmentRef?: string | null
}

function statusLabel(entry: EmailLogEntry): string {
  if (entry.status === 'sent') return 'Sent'
  if (entry.status === 'failed') return 'Failed'
  return 'Queued — not sent yet'
}

export default function EmailComposeModal({
  initial,
  onClose,
  onToast,
}: {
  initial: EmailComposeInitial
  onClose: () => void
  onToast: (msg: string) => void
}) {
  const [recipient, setRecipient] = useState(initial.recipient)
  const [subject, setSubject] = useState(initial.subject)
  const [body, setBody] = useState(initial.body)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [result, setResult] = useState<EmailLogEntry | null>(null)
  const [log, setLog] = useState<EmailLogEntry[]>([])
  const recipientRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    recipientRef.current?.focus()
  }, [])

  const loadLog = useCallback(async () => {
    try {
      setLog(
        await listEmailLog({
          customerId: initial.customerId ?? undefined,
          transactionId: initial.transactionId ?? undefined,
          limit: 5,
        }),
      )
    } catch {
      // The log is context, not the task: a failed load
      // leaves it empty rather than blocking composing.
      setLog([])
    }
  }, [initial.customerId, initial.transactionId])

  useEffect(() => {
    void loadLog()
  }, [loadLog])

  async function doQueue() {
    setBusy(true)
    setError(null)
    try {
      const entry = await queueEmail({
        recipient: recipient.trim() || null,
        subject,
        body,
        customer_id: initial.customerId ?? null,
        transaction_id: initial.transactionId ?? null,
        attachment_type: initial.attachmentType,
        attachment_ref: initial.attachmentRef ?? null,
      })
      setResult(entry)
      if (entry.status === 'sent') {
        onToast(`Email sent to ${entry.recipient}.`)
      } else if (entry.status === 'failed') {
        onToast(`Email to ${entry.recipient} failed: ${entry.error ?? 'unknown error'}`)
      } else {
        onToast(
          `Email to ${entry.recipient} queued — not sent yet (${entry.error ?? 'waiting to send'}).`,
        )
      }
      await loadLog()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  async function doSendQueued() {
    setBusy(true)
    setError(null)
    try {
      const summary = await sendQueuedEmailLog()
      if (!summary.smtp_configured) {
        onToast(
          `SMTP is not configured — ${summary.total} email(s) stay queued in the sent log.`,
        )
      } else if (summary.failed.length > 0) {
        onToast(
          `Sent ${summary.sent}; ${summary.failed.length} failed: ${summary.failed
            .map((f) => `${f.recipient} (${f.reason})`)
            .join('; ')}`,
        )
      } else {
        onToast(`Sent ${summary.sent} queued email(s).`)
      }
      await loadLog()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div
      className="modal-overlay"
      role="dialog"
      aria-modal="true"
      aria-label="Email compose"
    >
      <div className="modal">
        <div className="modal-head">
          <h2>Email</h2>
          <button
            type="button"
            className="modal-x"
            aria-label="Close email compose"
            onClick={onClose}
          >
            ✕
          </button>
        </div>

        {error && (
          <div className="error" role="alert">
            <span>{error}</span>
            <button
              type="button"
              className="banner-x"
              aria-label="Dismiss error"
              onClick={() => setError(null)}
            >
              ✕
            </button>
          </div>
        )}

        <label className="total-row">
          <span>To</span>
          <input
            ref={recipientRef}
            className="screen-input"
            type="email"
            value={recipient}
            placeholder="customer@example.com"
            onChange={(e) => setRecipient(e.target.value)}
          />
        </label>
        <label className="total-row">
          <span>Subject</span>
          <input
            className="screen-input"
            value={subject}
            maxLength={200}
            onChange={(e) => setSubject(e.target.value)}
          />
        </label>
        <label className="total-row">
          <span>Message</span>
          <textarea
            className="screen-input"
            rows={8}
            value={body}
            maxLength={10000}
            onChange={(e) => setBody(e.target.value)}
          />
        </label>

        <p className="hint">
          {initial.attachmentType === 'statement' &&
            `The statement PDF for ${initial.attachmentRef ?? ''} is attached when the email is sent.`}
          {initial.attachmentType === 'invoice' &&
            'No PDF is attached — the invoice details are in the message above. Use Print / Save as PDF on the invoice if you need a file to attach manually.'}
          {initial.attachmentType === 'none' && 'No attachment.'}{' '}
          Sending uses the store SMTP server when one is configured;
          until then the email waits in the sent log below and goes
          out when SMTP is set up. The status after queueing is the
          real status — queued means not sent yet.
        </p>

        {result && (
          <p className="screen-meta" role="status">
            <strong>{statusLabel(result)}</strong> — to {result.recipient}
            {result.attachment_file_name
              ? `, attached ${result.attachment_file_name}`
              : ''}
            {result.error ? ` (${result.error})` : ''}
          </p>
        )}

        <div className="modal-foot">
          <button
            type="button"
            className="screen-btn screen-btn-primary"
            disabled={busy || result !== null || !subject.trim() || !body.trim()}
            onClick={() => void doQueue()}
          >
            {busy ? 'Queueing…' : 'Queue email'}
          </button>
          <button
            type="button"
            className="screen-btn"
            disabled={busy}
            onClick={() => void doSendQueued()}
          >
            Send queued now
          </button>
          <button type="button" className="screen-btn" onClick={onClose}>
            Close
          </button>
        </div>

        {log.length > 0 && (
          <>
            <h3>Recent email for this {initial.transactionId ? 'invoice' : 'customer'}</h3>
            <table className="screen-table">
              <thead>
                <tr>
                  <th>When</th>
                  <th>To</th>
                  <th>Subject</th>
                  <th>Attachment</th>
                  <th>Status</th>
                </tr>
              </thead>
              <tbody>
                {log.map((entry) => (
                  <tr key={entry.id}>
                    <td>{new Date(entry.created_at).toLocaleString('en-CA')}</td>
                    <td>{entry.recipient}</td>
                    <td>{entry.subject}</td>
                    <td>
                      {entry.attachment_type}
                      {entry.attachment_ref ? ` ${entry.attachment_ref}` : ''}
                      {entry.attachment_file_name
                        ? ` (${entry.attachment_file_name})`
                        : ''}
                    </td>
                    <td title={entry.error ?? undefined}>{statusLabel(entry)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </>
        )}
      </div>
    </div>
  )
}
