// Frameling sprite sheet importer for Unity (checked in Unity 6.6).
// Keep one copy anywhere under Assets, with FramelingSheetImporter.asmdef beside it (a second copy gets a Console warning). When a PNG has a Frameling .json
// beside it, this cuts the PNG into sprites and makes an animation clip (.anim) for each of your clips, next to the PNG.
// Re-export to update them. With the 2D Sprite package (2D projects have it) the sprites keep their ids when you re-export;
// without it the older cutting API is used, so the project still compiles.
#if UNITY_EDITOR
using System.Collections.Generic;
using System.IO;
using System.Linq;
using UnityEditor;
#if FRAMELING_2D_SPRITE
using UnityEditor.U2D.Sprites;
#endif
using UnityEngine;

public class FramelingSheetImporter : AssetPostprocessor
{
    [System.Serializable] public class FrameData { public string name; public float x, y, w, h, pivotX, pivotY, borderL, borderB, borderR, borderT; }
    [System.Serializable] public class AnimData { public string name; public float fps; public bool loop; public string[] frames; public int[] holds; }
    [System.Serializable] public class SheetData { public string format; public int version; public string image; public int width, height; public float pixelsPerUnit; public bool pixelArt; public FrameData[] frames; public AnimData[] animations; }

    // Says so in the Console when another copy of this importer is in the project (an older script in Assets/Editor, say):
    // both would cut every sheet, and the older one may be out of date. Once per editor session, so it doesn't repeat on every compile.
    [InitializeOnLoadMethod]
    static void WarnAboutOtherCopies()
    {
        if (SessionState.GetBool("Frameling.OtherImporterChecked", false)) return;
        // The asset database isn't ready while scripts load, and a reload can drop a waiting call, so it is marked done only once it ran.
        EditorApplication.delayCall += () =>
        {
            if (SessionState.GetBool("Frameling.OtherImporterChecked", false)) return;
            SessionState.SetBool("Frameling.OtherImporterChecked", true);
            var found = new List<string>();
            string own = null;
            foreach (var guid in AssetDatabase.FindAssets("FramelingSheetImporter t:MonoScript"))
            {
                var path = AssetDatabase.GUIDToAssetPath(guid);
                if (Path.GetFileName(path) != "FramelingSheetImporter.cs") continue;
                // This copy's own file is the one whose class is the running one.
                var script = AssetDatabase.LoadAssetAtPath<MonoScript>(path);
                if (script != null && script.GetClass() == typeof(FramelingSheetImporter)) own = path;
                else found.Add(path);
            }
            foreach (var other in found)
                Debug.LogWarning("Frameling: another copy of FramelingSheetImporter is in this project, so every sheet is cut twice. "
                    + "Delete the older file " + other + " (and the FramelingSheetImporter.asmdef beside it, if there is one) and keep " + (own ?? "the newer copy") + ".",
                    AssetDatabase.LoadAssetAtPath<MonoScript>(other));
        };
    }

    static SheetData Read(string pngPath)
    {
        var jsonPath = Path.ChangeExtension(pngPath, ".json");
        if (!File.Exists(jsonPath)) return null;
        var data = JsonUtility.FromJson<SheetData>(File.ReadAllText(jsonPath));
        return data != null && data.format == "frameling-unity" ? data : null;
    }

    void OnPreprocessTexture()
    {
        var data = Read(assetPath);
        if (data == null) return;
        var importer = (TextureImporter)assetImporter;
        importer.textureType = TextureImporterType.Sprite;
        importer.spriteImportMode = SpriteImportMode.Multiple;
        importer.spritePixelsPerUnit = data.pixelsPerUnit;
        importer.mipmapEnabled = false;
        importer.alphaIsTransparency = true;
        // Unity shrinks pictures bigger than the max size (2048 unless told), which would put every cut in the wrong place.
        var biggest = Mathf.Max(data.width, data.height);
        var size = 32;
        while (size < biggest && size < 16384) size *= 2;
        importer.maxTextureSize = size;
        if (data.pixelArt)
        {
            importer.filterMode = FilterMode.Point;
            importer.textureCompression = TextureImporterCompression.Uncompressed;
        }

        Cut(importer, data);
    }

#if FRAMELING_2D_SPRITE
    static void Cut(TextureImporter importer, SheetData data)
    {
        var factory = new SpriteDataProviderFactories();
        factory.Init();
        var provider = factory.GetSpriteEditorDataProviderFromObject(importer);
        provider.InitSpriteEditorDataProvider();
        // Keep each sprite's id across re-imports, so scenes and clips that use it don't break.
        var old = new Dictionary<string, GUID>();
        foreach (var r in provider.GetSpriteRects()) old[r.name] = r.spriteID;
        var rects = data.frames.Select(f => new SpriteRect
        {
            name = f.name,
            rect = new Rect(f.x, f.y, f.w, f.h),
            alignment = SpriteAlignment.Custom,
            pivot = new Vector2(f.pivotX, f.pivotY),
            border = new Vector4(f.borderL, f.borderB, f.borderR, f.borderT),
            spriteID = old.TryGetValue(f.name, out var id) ? id : GUID.Generate(),
        }).ToArray();
        provider.SetSpriteRects(rects);
        var ids = provider.GetDataProvider<ISpriteNameFileIdDataProvider>();
        if (ids != null) ids.SetNameFileIdPairs(rects.Select(r => new SpriteNameFileIdPair(r.name, r.spriteID)).ToList());
        provider.Apply();
    }
#else
    // No 2D Sprite package in this project: cut with the older API every Unity has.
    static void Cut(TextureImporter importer, SheetData data)
    {
#pragma warning disable 618
        importer.spritesheet = data.frames.Select(f => new SpriteMetaData
        {
            name = f.name,
            rect = new Rect(f.x, f.y, f.w, f.h),
            alignment = (int)SpriteAlignment.Custom,
            pivot = new Vector2(f.pivotX, f.pivotY),
            border = new Vector4(f.borderL, f.borderB, f.borderR, f.borderT),
        }).ToArray();
#pragma warning restore 618
    }
#endif

    static void OnPostprocessAllAssets(string[] imported, string[] deleted, string[] moved, string[] movedFrom)
    {
        foreach (var path in imported)
        {
            if (!path.EndsWith(".png", System.StringComparison.OrdinalIgnoreCase)) continue;
            var data = Read(path);
            if (data == null || data.animations == null || data.animations.Length == 0) continue;
            var png = path;
            // Assets can't be made while importing, so the clips wait until it's done.
            EditorApplication.delayCall += () => MakeClips(png, data);
        }
    }

    static void MakeClips(string pngPath, SheetData data)
    {
        var sprites = new Dictionary<string, Sprite>();
        foreach (var s in AssetDatabase.LoadAllAssetsAtPath(pngPath).OfType<Sprite>()) sprites[s.name] = s;
        var folder = Path.GetDirectoryName(pngPath).Replace('\\', '/');
        var baseName = Path.GetFileNameWithoutExtension(pngPath);
        foreach (var a in data.animations)
        {
            var keys = new List<ObjectReferenceKeyframe>();
            float t = 0;
            int lastHold = 1;
            for (int i = 0; i < a.frames.Length; i++)
            {
                if (!sprites.TryGetValue(a.frames[i], out var sprite)) continue;
                keys.Add(new ObjectReferenceKeyframe { time = t, value = sprite });
                t += a.holds[i] / a.fps;
                lastHold = a.holds[i];
            }
            if (keys.Count == 0) continue;
            // Unity ends a clip one frame after its last key, so a last frame held for more than one frame
            // needs a key on its own final tick (and none at all when it is held for one).
            if (lastHold > 1) keys.Add(new ObjectReferenceKeyframe { time = t - 1f / a.fps, value = keys[keys.Count - 1].value });
            var clip = new AnimationClip { frameRate = a.fps };
            AnimationUtility.SetObjectReferenceCurve(clip, EditorCurveBinding.PPtrCurve("", typeof(SpriteRenderer), "m_Sprite"), keys.ToArray());
            var settings = AnimationUtility.GetAnimationClipSettings(clip);
            settings.loopTime = a.loop;
            AnimationUtility.SetAnimationClipSettings(clip, settings);
            // Looping clips wrap; the others stay on their last frame. (Backward and back and forth are already in the order of the keys.)
            clip.wrapMode = a.loop ? WrapMode.Loop : WrapMode.ClampForever;
            var clipPath = folder + "/" + baseName + "_" + a.name + ".anim";
            var existing = AssetDatabase.LoadAssetAtPath<AnimationClip>(clipPath);
            if (existing != null)
            {
                EditorUtility.CopySerialized(clip, existing);
                EditorUtility.SetDirty(existing);
            }
            else AssetDatabase.CreateAsset(clip, clipPath);
        }
        AssetDatabase.SaveAssets();
    }
}
#endif
