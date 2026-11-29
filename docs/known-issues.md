# Known issues

## What is known to be wrong

The open bugs are the [Bounties](../BOUNTIES.md) board; fixes for them are wanted (see
[CONTRIBUTING.md](../CONTRIBUTING.md)). What a new player meets, in short:

- **The first session on a new cache** stutters, and objects drop in for a frame while
  their pipelines are made (quick start, step 5); a cold shader cache (no step 4) is
  black or very slow for minutes. After a driver update the pipeline cache is cold again.
- **A character's skin can show the wrong texture for a whole scene**: a striped
  wood-grain pattern or coloured noise over the face and neck, hair and clothes right
  ([BOUNTIES.md](../BOUNTIES.md) #2). Two cases with the same look are
  fixed by the launcher's set (`VICTORY_BAKE_ROOM=1`, `VICTORY_HELD_LEVELS_TILED=1`).
- **A rare one-frame flicker**: black on skin a few times in ten minutes outdoors, or grey on
  other materials (the cell's dirty window glass, a phone): a texture slot shown on its
  stand-in while a new texture's upload runs ([BOUNTIES.md](../BOUNTIES.md) #1).
- **A 1-2 s stall at every world start and save load**, and the biggest hitches in the
  first 20 s after a load ([BOUNTIES.md](../BOUNTIES.md) #7, #8).
- **Flat bright-green vehicles**, a few (two wave64 compute shaders without a wave32 form;
  their draws are dropped; #5).
- Some textures change after their upload unnoticed and are shown stale for a while (#3);
  faces that do not animate in some cutscenes (#4); banding indoors (#6); a rare crash when
  the window is closed (#9).
- **Memory:** about 21-22 GB private in the first minutes of a late save, growing to about
  28 GB over a long session as the card fills up to its keep line (the card's memory is
  mirrored in the process's commit); tight on a 32 GB PC without a paging file. On a 16 GB
  card the card can fill after a long time outdoors; textures that do not fit show black
  (faces, patches).
