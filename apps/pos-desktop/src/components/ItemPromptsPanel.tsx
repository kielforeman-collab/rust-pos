// Item prompts at the till (Wave 8 #28, migration 0038):
// prompt groups assigned to products/categories ask their
// questions in a till modal when a prompted item is added
// to the cart. Required prompts block checkout until
// answered; answers print on the invoice/ticket.
// Management is Manager/Admin server-side (PricingManage).

import { useCallback, useEffect, useState } from 'react'
import {
  createItemPrompt,
  createPromptAssignment,
  createPromptGroup,
  deletePromptAssignment,
  listPromptGroups,
  searchProducts,
  updateItemPrompt,
  updatePromptGroup,
} from '../api'
import type { PromptGroupView } from '../types'

export default function ItemPromptsPanel({
  onToast,
}: {
  onToast: (msg: string) => void
}) {
  const [groups, setGroups] = useState<PromptGroupView[]>([])
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [newGroupName, setNewGroupName] = useState('')
  // Per-group draft inputs, keyed by group id.
  const [promptText, setPromptText] = useState<Record<string, string>>({})
  const [promptRequired, setPromptRequired] = useState<Record<string, boolean>>({})
  const [assignCategory, setAssignCategory] = useState<Record<string, string>>({})
  const [assignSku, setAssignSku] = useState<Record<string, string>>({})

  const load = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      setGroups(await listPromptGroups(true))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    void load()
  }, [load])

  async function run(action: () => Promise<string>) {
    setError(null)
    try {
      onToast(await action())
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <div className="screen-panel">
      <div className="screen-head" style={{ marginBottom: 8 }}>
        <h3>Item prompts ({groups.length} groups)</h3>
        <div className="screen-actions">
          <button
            type="button"
            className="screen-btn"
            disabled={loading}
            onClick={() => void load()}
          >
            {loading ? 'Loading…' : 'Refresh'}
          </button>
        </div>
      </div>

      <p className="screen-note" style={{ marginBottom: 8 }}>
        Adding a prompted item opens a modal at the till. Required
        prompts block checkout until answered; answers are saved on
        the line and printed on the invoice. Assign a group to a
        product SKU or a whole category (e.g. INTERIOR).
      </p>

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

      <div className="screen-form-row">
        <label>
          New prompt group
          <input
            className="screen-input"
            value={newGroupName}
            placeholder="e.g. Tintable bases"
            onChange={(e) => setNewGroupName(e.target.value)}
          />
        </label>
        <button
          type="button"
          className="screen-btn screen-btn-primary"
          disabled={!newGroupName.trim()}
          onClick={() =>
            void run(async () => {
              const created = await createPromptGroup(newGroupName.trim())
              setNewGroupName('')
              return `Prompt group “${created.name}” created.`
            })
          }
        >
          Add group
        </button>
      </div>

      {groups.length === 0 ? (
        <p className="screen-empty">No prompt groups yet.</p>
      ) : (
        groups.map((group) => (
          <div key={group.id} className="screen-sub">
            <h4>
              {group.name} {group.active ? '' : '(retired)'}{' '}
              <button
                type="button"
                className="screen-btn"
                onClick={() =>
                  void run(async () => {
                    await updatePromptGroup(group.id, { active: !group.active })
                    return group.active
                      ? `Prompt group ${group.name} retired — it will not fire.`
                      : `Prompt group ${group.name} reactivated.`
                  })
                }
              >
                {group.active ? 'Retire group' : 'Reactivate group'}
              </button>
            </h4>

            {group.prompts.length === 0 ? (
              <p className="screen-empty">No prompts in this group yet.</p>
            ) : (
              <table className="screen-table">
                <thead>
                  <tr>
                    <th>Prompt</th>
                    <th>Required</th>
                    <th>Status</th>
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {group.prompts.map((prompt) => (
                    <tr key={prompt.id}>
                      <td>{prompt.text}</td>
                      <td>{prompt.required ? 'Required' : 'Optional'}</td>
                      <td>{prompt.active ? 'Active' : 'Retired'}</td>
                      <td>
                        <button
                          type="button"
                          className="screen-btn"
                          onClick={() =>
                            void run(async () => {
                              await updateItemPrompt(prompt.id, {
                                required: !prompt.required,
                              })
                              return `Prompt “${prompt.text}” is now ${
                                prompt.required ? 'optional' : 'required'
                              }.`
                            })
                          }
                        >
                          {prompt.required ? 'Make optional' : 'Make required'}
                        </button>{' '}
                        <button
                          type="button"
                          className="screen-btn"
                          onClick={() =>
                            void run(async () => {
                              await updateItemPrompt(prompt.id, {
                                active: !prompt.active,
                              })
                              return prompt.active
                                ? `Prompt “${prompt.text}” retired.`
                                : `Prompt “${prompt.text}” reactivated.`
                            })
                          }
                        >
                          {prompt.active ? 'Retire' : 'Reactivate'}
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}

            <div className="screen-form-row">
              <label>
                New prompt
                <input
                  className="screen-input"
                  value={promptText[group.id] ?? ''}
                  placeholder="e.g. Colour / formula?"
                  aria-label={`New prompt for ${group.name}`}
                  onChange={(e) =>
                    setPromptText((prev) => ({ ...prev, [group.id]: e.target.value }))
                  }
                />
              </label>
              <label>
                <input
                  type="checkbox"
                  checked={promptRequired[group.id] ?? false}
                  onChange={(e) =>
                    setPromptRequired((prev) => ({
                      ...prev,
                      [group.id]: e.target.checked,
                    }))
                  }
                />{' '}
                Required
              </label>
              <button
                type="button"
                className="screen-btn"
                disabled={!(promptText[group.id] ?? '').trim()}
                onClick={() =>
                  void run(async () => {
                    const created = await createItemPrompt(group.id, {
                      text: (promptText[group.id] ?? '').trim(),
                      required: promptRequired[group.id] ?? false,
                      sort_order: group.prompts.length + 1,
                    })
                    setPromptText((prev) => ({ ...prev, [group.id]: '' }))
                    return `Prompt “${created.text}” added to ${group.name}.`
                  })
                }
              >
                Add prompt
              </button>
            </div>

            <p className="screen-note">
              Assigned to:{' '}
              {group.assignments.length === 0
                ? 'nothing yet — prompts never fire until assigned.'
                : group.assignments.map((a) => (
                    <span key={a.id}>
                      {a.category
                        ? `category ${a.category}`
                        : `product ${(a.product_id ?? '').slice(0, 8)}`}{' '}
                      <button
                        type="button"
                        className="screen-btn"
                        aria-label={`Unassign ${group.name}`}
                        onClick={() =>
                          void run(async () => {
                            await deletePromptAssignment(a.id)
                            return `Unassigned ${group.name}.`
                          })
                        }
                      >
                        Unassign
                      </button>{' '}
                    </span>
                  ))}
            </p>
            <div className="screen-form-row">
              <label>
                Assign category
                <input
                  className="screen-input"
                  value={assignCategory[group.id] ?? ''}
                  placeholder="e.g. INTERIOR"
                  aria-label={`Assign ${group.name} to category`}
                  onChange={(e) =>
                    setAssignCategory((prev) => ({
                      ...prev,
                      [group.id]: e.target.value,
                    }))
                  }
                />
              </label>
              <button
                type="button"
                className="screen-btn"
                disabled={!(assignCategory[group.id] ?? '').trim()}
                onClick={() =>
                  void run(async () => {
                    await createPromptAssignment(group.id, {
                      category: (assignCategory[group.id] ?? '').trim(),
                    })
                    setAssignCategory((prev) => ({ ...prev, [group.id]: '' }))
                    return `${group.name} assigned to category.`
                  })
                }
              >
                Assign category
              </button>
              <label>
                Assign product SKU
                <input
                  className="screen-input"
                  value={assignSku[group.id] ?? ''}
                  placeholder="e.g. BM-REGAL-1G"
                  aria-label={`Assign ${group.name} to product SKU`}
                  onChange={(e) =>
                    setAssignSku((prev) => ({ ...prev, [group.id]: e.target.value }))
                  }
                />
              </label>
              <button
                type="button"
                className="screen-btn"
                disabled={!(assignSku[group.id] ?? '').trim()}
                onClick={() =>
                  void run(async () => {
                    const sku = (assignSku[group.id] ?? '').trim()
                    const found = await searchProducts({ sku, limit: 1 })
                    if (found.length === 0) throw new Error(`Unknown SKU: ${sku}`)
                    await createPromptAssignment(group.id, {
                      product_id: found[0].product_id,
                    })
                    setAssignSku((prev) => ({ ...prev, [group.id]: '' }))
                    return `${group.name} assigned to ${found[0].sku}.`
                  })
                }
              >
                Assign product
              </button>
            </div>
          </div>
        ))
      )}
    </div>
  )
}
