import { Button } from "@astryxdesign/core/Button";
import { CodeBlock } from "@astryxdesign/core/CodeBlock";
import { Dialog, DialogHeader } from "@astryxdesign/core/Dialog";
import { HStack } from "@astryxdesign/core/HStack";
import { Layout, LayoutContent, LayoutFooter } from "@astryxdesign/core/Layout";
import { Link } from "@astryxdesign/core/Link";
import { List, ListItem } from "@astryxdesign/core/List";
import { TextInput } from "@astryxdesign/core/TextInput";
import { type ReactNode, useState } from "react";

import type { Answers, AppManifest, Setting } from "./apps";

interface Props {
  app: AppManifest;
  answers: Answers;
  save: (answers: Answers) => void;
  close: () => void;
  /** Goes on with installing. Without it, they came to look or to change something. */
  install?: (answers: Answers) => void;
}

export function Settings({ app, answers, save, close, install }: Props) {
  const [draft, setDraft] = useState(answers);
  const [checked, setChecked] = useState(false);
  const asked = app.settings.map((setting) => ({ setting, id: `${app.id}.${setting.key}` }));
  const wrong = ({ setting, id }: (typeof asked)[number]) => problem(setting, draft[id], install !== undefined);

  const done = () => {
    setChecked(true);
    if (asked.some(wrong)) return;
    save(draft);
    close();
    install?.(draft);
  };
  const later = () => {
    close();
    install?.(answers);
  };

  return (
    <Dialog isOpen onOpenChange={close} purpose="info" width={500} maxHeight="calc(100dvh - 32px)" padding={6}>
      <Layout
        header={<DialogHeader title={`Set up ${app.name}`} onOpenChange={close} />}
        content={
          <LayoutContent>
            {asked.map((one) => {
              const { setting, id } = one;
              const why = checked ? wrong(one) : undefined;
              return (
                <section key={id} className="settings">
                  <p>{setting.help}</p>
                  {setting.steps.length > 0 && (
                    <List listStyle="decimal" className="settings-steps">
                      {setting.steps.map((step) => (
                        <ListItem key={step} {...parts(step)} />
                      ))}
                    </List>
                  )}
                  <TextInput
                    label={setting.label}
                    type={setting.kind === "secret" ? "password" : "text"}
                    placeholder={setting.example && `Example: ${setting.example}`}
                    statusVariant="detached"
                    size="lg"
                    autoComplete="off"
                    hasSpellCheck={false}
                    hasClear
                    value={draft[id] ?? ""}
                    status={why ? { type: "error", message: why } : undefined}
                    onChange={(answer) => setDraft({ ...draft, [id]: answer.trim() })}
                    onEnter={done}
                  />
                </section>
              );
            })}
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} justify="end">
              {install && app.settings.every((s) => s.optional) ? (
                <Button label="Do this later" size="lg" variant="ghost" onClick={later} />
              ) : (
                <Button label="Cancel" size="lg" variant="ghost" onClick={close} />
              )}
              <Button label={install ? "Save and install" : "Save"} size="lg" variant="primary" onClick={done} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}

function problem({ label, length, optional }: Setting, answer = "", needed: boolean): string | undefined {
  if (!answer) return optional && !needed ? undefined : `Enter your ${label}.`;
  if (length && answer.length !== length) return `The ${label} should be ${length} characters. This one is ${answer.length}.`;
}

/** A web address becomes a link, and `this` something to copy. */
function parts(step: string): { label: ReactNode; description?: ReactNode } {
  const [, before = step, copy] = /^(.*?)\s*`(.+)`$/.exec(step) ?? [];
  const label = before.split(/(https:\/\/\S+)/).map((part) =>
    part.startsWith("https://") ? (
      <Link key={part} href={part} isExternalLink hasUnderline>
        {part.replace("https://", "")}
      </Link>
    ) : (
      part
    ),
  );
  return { label, description: copy && <CodeBlock className="settings-copy" code={copy} size="sm" isWrapped width="100%" /> };
}
