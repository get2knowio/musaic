import { Link } from "react-router-dom";

/** Where the Settings page finds the AcoustID key field (see FingerprintSection). */
export const ACOUSTID_KEY_HASH = "#acoustid-key";

/**
 * What an AcoustID key is for, said where matching by audio is asked for and
 * there is none. Nothing is requested; the link goes to the key field.
 */
export default function AcoustidKeyExplanation() {
  return (
    <p className="text-sm text-fg-2 leading-relaxed">
      With an AcoustID key, Musaic can match albums by their audio when names and tags are not
      enough. It is free for non-commercial use.{" "}
      <Link to={`/settings${ACOUSTID_KEY_HASH}`} className="text-accent hover:underline">
        Add a key in Settings
      </Link>
    </p>
  );
}
