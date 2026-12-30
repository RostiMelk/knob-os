import { Button } from "@astryxdesign/core/Button";
import { CodeBlock } from "@astryxdesign/core/CodeBlock";
import { Dialog, DialogHeader } from "@astryxdesign/core/Dialog";
import { HStack } from "@astryxdesign/core/HStack";
import { Layout, LayoutContent, LayoutFooter } from "@astryxdesign/core/Layout";
import { Link } from "@astryxdesign/core/Link";
import { List, ListItem } from "@astryxdesign/core/List";
import { TextInput } from "@astryxdesign/core/TextInput";
import { type ReactNode, useState } from "react";

import type { AppManifest, Setting } from "./apps";

/** By `app.key`, the way the knob reads them. */
export type Answers = Record<string, string>;

interface Props {
  apps: AppManifest[];
  answers: Answers;
  save: (answers: Answers) => void;
  close: () => void;
}

export function Settings({ apps, answers, save, close }: Props) {
  const [draft, setDraft] = useState(answers);
  const [checked, setChecked] = useState(false);
  const asked = apps.flatMap((app) => app.settings.map((setting) => ({ app, setting, id: `${app.id}.${setting.key}` })));

  const done = () => {
    setChecked(true);
    if (asked.some(({ id, setting }) => wrong(setting, draft[id]))) return;
    save(draft);
    close();
  };

  return (
    <Dialog isOpen onOpenChange={close} purpose="info" width={500} maxHeight="calc(100dvh - 32px)" padding={6}>
      <Layout
        header={<DialogHeader title="Advanced settings" onOpenChange={close} />}
        content={
          <LayoutContent>
            {asked.map(({ app, setting, id }) => {
              const why = checked ? wrong(setting, draft[id]) : undefined;
              return (
                <section key={id} className="settings">
                  <h3>
                    {app.name} {setting.label}
                  </h3>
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
                    placeholder={setting.example && `Like ${setting.example}`}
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
              <Button label="Cancel" size="lg" variant="ghost" onClick={close} />
              <Button label="Save" size="lg" variant="primary" onClick={done} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}

function wrong({ label, length, optional }: Setting, answer = ""): string | undefined {
  if (!answer) return optional ? undefined : `It needs a ${label}.`;
  if (length && answer.length !== length) return `A ${label} has ${length} characters. This one has ${answer.length}.`;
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
