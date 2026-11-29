import { useId, useState, type ReactElement, type ReactNode } from 'react';
import { Check, ChevronUp, Circle, ListTodo, PanelRightClose, Plus, Trash2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { useI18n } from './i18n';
import { OverflowingLabel } from './overflow-label';
import type { ArchivedTodo, EditorTodo, EditorTodoFile } from './editor-todos';

export interface TodoArchiveGroup {
  uri: string;
  name: string;
  entries: readonly ArchivedTodo[];
}

export interface EditorTodosColumnProps {
  files: readonly EditorTodoFile[];
  archives: readonly TodoArchiveGroup[];
  collapsed: boolean;
  onCollapsedChange(collapsed: boolean): void;
  onAdd(): void;
  onOpen(file: EditorTodoFile, todo: EditorTodo): void;
  onDone(file: EditorTodoFile, todo: EditorTodo): void;
  onDeleteArchived(uri: string, index: number): void;
  onRestoreArchived(uri: string, index: number): void;
  onDeleteAllArchived(): void;
}

function WithTooltip({
  trigger,
  label,
  side,
  children,
}: {
  trigger: ReactElement;
  label: string;
  side: 'bottom' | 'left';
  children: ReactNode;
}) {
  return (
    <Tooltip>
      <TooltipTrigger render={trigger}>{children}</TooltipTrigger>
      <TooltipContent side={side}>{label}</TooltipContent>
    </Tooltip>
  );
}

export function EditorTodosColumn({
  files,
  archives,
  collapsed,
  onCollapsedChange,
  onAdd,
  onOpen,
  onDone,
  onDeleteArchived,
  onRestoreArchived,
  onDeleteAllArchived,
}: EditorTodosColumnProps) {
  const { t } = useI18n();
  const [archiveOpen, setArchiveOpen] = useState(false);
  const archiveListId = useId();
  const count = files.reduce((total, file) => total + file.todos.length, 0);
  const archivedCount = archives.reduce((total, group) => total + group.entries.length, 0);
  if (collapsed) {
    const expand = t('code-editor.todos.expand', { count });
    return (
      <aside
        aria-label={t('code-editor.todos.label')}
        className="editor-todos"
        data-collapsed="true"
        data-testid="editor-todos"
      >
        <WithTooltip
          label={expand}
          side="left"
          trigger={
            <button
              aria-label={expand}
              className="editor-todos-strip"
              onClick={() => onCollapsedChange(false)}
              type="button"
            />
          }
        >
          <ListTodo aria-hidden="true" />
          <span className="editor-todos-count">{count}</span>
        </WithTooltip>
      </aside>
    );
  }
  const add = t('code-editor.todos.add');
  const collapse = t('code-editor.todos.collapse');
  const shownFiles = files.filter((file, index) => index === 0 || file.todos.length > 0);
  const canRestore = files[0] !== undefined && !files[0].readOnly;
  return (
    <aside
      aria-label={t('code-editor.todos.label')}
      className="editor-todos"
      data-collapsed="false"
      data-testid="editor-todos"
    >
      <div className="editor-todos-header">
        <span className="editor-todos-title">{t('code-editor.todos.title')}</span>
        <span className="editor-todos-count" data-testid="editor-todos-count">
          {count}
        </span>
        <WithTooltip
          label={add}
          side="bottom"
          trigger={
            <Button
              aria-label={add}
              className="editor-todos-add"
              onClick={onAdd}
              size="icon-xs"
              variant="ghost"
            />
          }
        >
          <Plus aria-hidden="true" />
        </WithTooltip>
        <WithTooltip
          label={collapse}
          side="bottom"
          trigger={
            <Button
              aria-label={collapse}
              onClick={() => onCollapsedChange(true)}
              size="icon-xs"
              variant="ghost"
            />
          }
        >
          <PanelRightClose aria-hidden="true" />
        </WithTooltip>
      </div>
      <div className="editor-todos-list">
        {count === 0 ? <p className="editor-todos-empty">{t('code-editor.todos.none')}</p> : null}
        {shownFiles.map((file, fileIndex) => (
          <section
            aria-label={fileIndex === 0 ? undefined : file.name}
            className="editor-todos-file"
            key={file.uri}
          >
            {fileIndex === 0 ? null : <div className="editor-todos-file-name">{file.name}</div>}
            <ul className="editor-todos-rows">
              {file.todos.map((todo) => {
                const text = todo.text || t('code-editor.todos.empty-text');
                const line = todo.marker.start.line + 1;
                return (
                  <li
                    className="editor-todo-row"
                    data-empty={todo.text === '' || undefined}
                    key={`${todo.marker.start.line}:${todo.marker.start.character}`}
                  >
                    {file.readOnly ? (
                      <span aria-hidden="true" className="editor-todo-done" />
                    ) : (
                      <WithTooltip
                        label={t('code-editor.todos.done-tooltip')}
                        side="left"
                        trigger={
                          <button
                            aria-label={t('code-editor.todos.done', { text })}
                            className="editor-todo-done"
                            onClick={() => onDone(file, todo)}
                            type="button"
                          />
                        }
                      >
                        <Circle aria-hidden="true" className="editor-todo-done-ring" />
                        <Check aria-hidden="true" className="editor-todo-done-check" />
                      </WithTooltip>
                    )}
                    <button
                      aria-label={t('code-editor.todos.open', { text, line })}
                      className="editor-todo-open"
                      onClick={() => onOpen(file, todo)}
                      type="button"
                    >
                      <OverflowingLabel
                        className="editor-todo-text"
                        hoverArea=".editor-todo-open"
                        name={text}
                        revealOnParentFocus
                        textClassName="editor-todo-text-inner"
                      />
                      <span className="editor-todo-line">{line}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </section>
        ))}
      </div>
      {archivedCount > 0 ? (
        <div className="editor-todos-archive" data-open={archiveOpen}>
          {archiveOpen ? (
            <ul className="editor-todos-rows editor-todos-archived" id={archiveListId}>
              {archives.flatMap((group) =>
                group.entries.map((entry, index) => {
                  const text = entry.text || t('code-editor.todos.empty-text');
                  const body = (
                    <>
                      <OverflowingLabel
                        className="editor-todo-text"
                        hoverArea=".editor-todo-archived-body"
                        name={text}
                        revealOnParentFocus={canRestore}
                        textClassName="editor-todo-text-inner"
                      />
                      <OverflowingLabel
                        className="editor-todo-meta"
                        hoverArea=".editor-todo-archived-body"
                        name={t('code-editor.todos.archived-meta', {
                          file: group.name,
                          line: entry.line + 1,
                          date: new Date(entry.archivedAt),
                        })}
                        revealOnParentFocus={canRestore}
                        textClassName="editor-todo-meta-text"
                      />
                    </>
                  );
                  return (
                    <li
                      className="editor-todo-row"
                      key={`${group.uri}:${index}:${entry.archivedAt}`}
                    >
                      {canRestore ? (
                        <WithTooltip
                          label={t('code-editor.todos.restore-tooltip')}
                          side="left"
                          trigger={
                            <button
                              aria-label={t('code-editor.todos.restore', { text })}
                              className="editor-todo-archived-body"
                              onClick={() => onRestoreArchived(group.uri, index)}
                              type="button"
                            />
                          }
                        >
                          {body}
                        </WithTooltip>
                      ) : (
                        <div className="editor-todo-archived-body">{body}</div>
                      )}
                      <WithTooltip
                        label={t('code-editor.todos.delete-tooltip')}
                        side="left"
                        trigger={
                          <Button
                            aria-label={t('code-editor.todos.delete', { text })}
                            className="editor-todo-delete"
                            onClick={() => onDeleteArchived(group.uri, index)}
                            size="icon-xs"
                            variant="ghost"
                          />
                        }
                      >
                        <Trash2 aria-hidden="true" />
                      </WithTooltip>
                    </li>
                  );
                }),
              )}
            </ul>
          ) : null}
          <div className="editor-todos-archive-header">
            <button
              aria-controls={archiveOpen ? archiveListId : undefined}
              aria-expanded={archiveOpen}
              className="editor-todos-archive-toggle"
              onClick={() => setArchiveOpen((open) => !open)}
              type="button"
            >
              <ChevronUp aria-hidden="true" className="editor-todos-archive-chevron" />
              <span>{t('code-editor.todos.archived')}</span>
              <span className="editor-todos-count">{archivedCount}</span>
            </button>
            {archiveOpen ? (
              <Button
                className="editor-todos-delete-all"
                onClick={onDeleteAllArchived}
                size="xs"
                variant="ghost"
              >
                {t('code-editor.todos.delete-all')}
              </Button>
            ) : null}
          </div>
        </div>
      ) : null}
    </aside>
  );
}
