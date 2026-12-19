// Item prompts at the till (Wave 8 #28): adding a prompted
// item opens this modal. Required prompts must be answered
// before the answers can be saved — and checkout re-checks
// server-side, so a required prompt can never slip through
// unanswered. Removing the item is the way out without
// answering.

import { useEffect, useRef, useState } from 'react'
import type { ApplicableItemPrompt, CartPromptAnswer } from '../types'

interface ItemPromptModalProps {
  description: string
  prompts: ApplicableItemPrompt[]
  initialAnswers: CartPromptAnswer[]
  onSave: (answers: CartPromptAnswer[]) => void
  onRemoveItem: () => void
}

export default function ItemPromptModal({
  description,
  prompts,
  initialAnswers,
  onSave,
  onRemoveItem,
}: ItemPromptModalProps) {
  const [values, setValues] = useState<Record<string, string>>(() =>
    Object.fromEntries(initialAnswers.map((a) => [a.prompt_id, a.answer])),
  )
  const firstRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    firstRef.current?.focus()
  }, [])

  const missingRequired = prompts.filter(
    (p) => p.required && !(values[p.id] ?? '').trim(),
  )

  function save() {
    onSave(
      prompts
        .filter((p) => (values[p.id] ?? '').trim())
        .map((p) => ({
          prompt_id: p.id,
          answer: (values[p.id] ?? '').trim(),
          text: p.text,
          required: p.required,
          group_name: p.group_name,
        })),
    )
  }

  return (
    <div
      className="modal-overlay"
      role="dialog"
      aria-modal="true"
      aria-label={`Item prompts for ${description}`}
    >
      <div className="modal">
        <div className="modal-head">
          <h2>{description}</h2>
        </div>
        <p className="hint">
          {prompts[0]?.group_name
            ? `${prompts[0].group_name} — `
            : ''}
          answers print on the invoice.
          {missingRequired.length > 0
            ? ' Required prompts must be answered to complete the sale.'
            : ''}
        </p>
        {prompts.map((prompt, i) => (
          <label key={prompt.id} className="total-row">
            <span>
              {prompt.text}
              {prompt.required ? ' *' : ''}
            </span>
            <input
              ref={i === 0 ? firstRef : undefined}
              value={values[prompt.id] ?? ''}
              maxLength={500}
              aria-label={prompt.text}
              aria-required={prompt.required}
              placeholder={prompt.required ? 'Required' : 'Optional'}
              onChange={(e) =>
                setValues((prev) => ({ ...prev, [prompt.id]: e.target.value }))
              }
              onKeyDown={(e) => {
                if (e.key === 'Enter' && missingRequired.length === 0) save()
              }}
            />
          </label>
        ))}
        <div className="modal-foot">
          <button type="button" onClick={onRemoveItem}>
            Remove item
          </button>
          <button
            type="button"
            className="complete-btn"
            disabled={missingRequired.length > 0}
            onClick={save}
          >
            {missingRequired.length > 0
              ? `Answer required prompt${missingRequired.length === 1 ? '' : 's'}`
              : 'Save answers'}
          </button>
        </div>
      </div>
    </div>
  )
}
