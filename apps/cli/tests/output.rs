use anyhow::{Result, ensure};
use opencuts_core::{Command, Project};
use opencuts_media::{Settings, Tools};
use std::process::Command as Process;

#[test]
fn reject_unsafe_and_incompatible_settings() {
    for json in [
        r#"{"fps":"30;movie=/tmp/file"}"#,
        r#"{"width":721}"#,
        r#"{"fps":"1/0"}"#,
        r#"{"tracks":[0,0]}"#,
        r#"{"mode":"CBR","bitrate":0}"#,
        r#"{"encoder":"gif"}"#,
        r#"{"pixel":"yuv420p,split"}"#,
    ] {
        let s: Settings = serde_json::from_str(json).unwrap();
        assert!(s.validate("mp4").is_err(), "{json}");
    }
    assert!(serde_json::from_str::<Settings>(r#"{"widht":1280}"#).is_err());
}

#[test]
#[ignore = "Uses local FFmpeg"]
fn output_matrix() -> Result<()> {
    let tools = Tools::discover()?;
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("portrait.mkv");
    let ffmpeg = tools.0.join("ffmpeg");
    let video = "testsrc2=s=180x320:d=1:r=60,setparams=colorspace=bt709:color_trc=bt709:color_primaries=bt709";
    let status = Process::new(ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            video,
            "-f",
            "lavfi",
            "-i",
            "anullsrc=d=1",
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "1:a",
            "-c:v",
            "libx264",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(&src)
        .status()?;
    ensure!(status.success(), "Fixture failed");
    let p = Project::default().apply(Command::Append(tools.probe(&src)?))?;
    for (i,(ext,json)) in [
 ("mp4",r#"{"width":360,"height":640,"fps":"30000/1001","mode":"CBR","bitrate":1400,"tracks":[0,1],"sample_rate":44100,"audio_kbps":128}"#),
 ("mov",r#"{"encoder":"png","pixel":"rgba","tracks":[]}"#),
 ("mkv",r#"{"width":640,"height":360,"fps":"144","mode":"CQ","quality":25,"tracks":[1]}"#),
 ("webm",r#"{"encoder":"libvpx-vp9","mode":"VBR","bitrate":900,"width":320,"height":180}"#),
 ("gif",r#"{"encoder":"gif","pixel":"rgb8","width":160,"height":90,"fps":"15"}"#),
 ("mov",r#"{"encoder":"qtrle","pixel":"argb","tracks":[],"interval":[200000000,700000000]}"#),
 ("mp4",r#"{"encoder":"libx265","width":320,"height":180,"color":"BT.2020 HLG","input_color":"BT.709","pixel":"yuv420p10le"}"#),
 ("wav","{}"),("mp3","{}"),("flac","{}"),
 ("mp4",r#"{"width":320,"height":180,"encoder":"libx265","pixel":"yuv420p10le","color":"BT.2020 PQ"}"#),
 ("mp4",r#"{"width":320,"height":180,"fps":"240","color":"BT.709"}"#)
 ].into_iter().enumerate(){
 let s:Settings=serde_json::from_str(json)?;
 let dest=dir.path().join(format!("out{i}.{ext}"));
 println!("{ext} {json}");
 tools.render(&p,&s,&dest)?;
 let out=Process::new(tools.0.join("ffprobe")).args(["-v","error","-show_streams","-of","json"]).arg(&dest).output()?;
 ensure!(out.status.success(),"Probe failed");
 let value:serde_json::Value=serde_json::from_slice(&out.stdout)?;
 let streams=value["streams"].as_array().unwrap();
 let video=streams.iter().find(|x|x["codec_type"]=="video");
 if !Settings::candidates(ext).is_empty(){
 let v=video.unwrap();
 assert_eq!(v["width"],s.width);assert_eq!(v["height"],s.height);
 if ext!="gif"{assert_eq!(v["pix_fmt"],s.pixel);}
 if ext!="gif"{assert_eq!(v["r_frame_rate"],if s.fps.contains('/') {s.fps.clone()}else{format!("{}/1",s.fps)});}
 if s.fps=="240"{
 assert_eq!(v["nb_frames"],"240");
 }
 if i==1{
 let alpha=Process::new(tools.0.join("ffmpeg")).args(["-v","error","-i"]).arg(&dest).args(["-vf","alphaextract","-frames:v","1","-f","rawvideo","pipe:1"]).output()?;
 assert!(alpha.status.success());
 assert_eq!(alpha.stdout[0],0);
 assert_eq!(alpha.stdout[(s.width*s.height/2+s.width/2) as usize],255);
 }
 if s.interval.is_some(){assert_eq!(v["nb_frames"],"15");}
 if s.color=="BT.2020 HLG"{assert_eq!(v["color_transfer"],"arib-std-b67");}
 if s.color=="BT.2020 PQ"{assert_eq!(v["color_transfer"],"smpte2084");}
 }else{assert!(video.is_none());}
 let audio:Vec<_>=streams.iter().filter(|v|v["codec_type"]=="audio").collect();
 assert_eq!(audio.len(),if ext=="gif"{0}else{s.tracks.len()});
 for a in audio{assert_eq!(a["sample_rate"],s.sample_rate.to_string());}
 }
    Ok(())
}

#[test]
#[ignore = "Requires NVIDIA NVENC hardware and FFmpeg"]
fn nvenc_cli_render() -> Result<()> {
    let tools = Tools::discover()?;
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("source.mp4");
    let dest = dir.path().join("nvenc.mp4");
    let config = dir.path().join("settings.json");
    let project = dir.path().join("test.ocproject");
    let status = Process::new(tools.0.join("ffmpeg"))
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=640x360:r=60:d=0.5",
            "-c:v",
            "libx264",
        ])
        .arg(&source)
        .status()?;
    ensure!(status.success(), "Fixture failed");
    let p = Project::default().apply(Command::Append(tools.probe(&source)?))?;
    opencuts_project::save(&p, &project)?;
    std::fs::write(
        &config,
        r#"{"width":3840,"height":2160,"fps":"60","encoder":"h264_nvenc","mode":"VBR","bitrate":24000,"tracks":[]}"#,
    )?;
    let out = Process::new(env!("CARGO_BIN_EXE_opencuts-cli"))
        .arg("render")
        .arg(project)
        .arg(config)
        .arg(&dest)
        .output()?;
    ensure!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report = Process::new(tools.0.join("ffprobe"))
        .args(["-v", "error", "-show_streams", "-of", "json"])
        .arg(dest)
        .output()?;
    let data: serde_json::Value = serde_json::from_slice(&report.stdout)?;
    let v = &data["streams"][0];
    assert_eq!(v["width"], 3840);
    assert_eq!(v["height"], 2160);
    assert_eq!(v["nb_frames"], "30");
    assert_eq!(v["codec_name"], "h264");
    Ok(())
}
