// A folder of the owner's, by the names on the way to it.
import { Fragment } from "react";
import type { FolderKey } from "../core/model.ts";
import { namesIn } from "../core/folders.ts";
import { Said, displayName } from "./text.tsx";

export const FolderTrail = ({ path }: { path: FolderKey }) => (
  <span className="folder-trail wraps">
    {namesIn(path).map((name, i) => (
      <Fragment key={i}>
        {i > 0 && <i>{"\u203a"}</i>}
        <Said>{displayName(name)}</Said>
      </Fragment>
    ))}
  </span>
);
