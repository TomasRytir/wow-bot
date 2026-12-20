use super::*;
use wow_navigation::{LocomotionMode, MovementController, TerrainSampler};
pub fn run(m: &ArgMatches, op: &str) -> Result<()> {
    let input = read_json(Path::new(need(m, "input")?))?;
    if matches!(op, "compare" | "verify") {
        let candidate = read_json(Path::new(need(m, "candidate")?))?;
        if op == "verify" && input != candidate {
            bail!("assertion_failed")
        }
        return emit(
            m,
            &json!({"equal":input==candidate,"baseline":input,"candidate":candidate}),
        );
    }
    let root = PathBuf::from(need(m, "data-root")?);
    let start = serde_json::from_value::<wow_domain::WorldPosition>(input["from"].clone())?;
    let end = serde_json::from_value::<wow_domain::WorldPosition>(input["destination"].clone())?;
    anyhow::ensure!(
        start.map == end.map && input["locomotion"] == "Ground",
        "requires same-map ground rejection"
    );
    let terrain = TerrainSampler::new(root.join("maps")).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let ctl = MovementController::new_with_mmaps(terrain, root.join("mmaps"))
        .map_err(|e| anyhow::anyhow!("{e:?}"))?
        .with_maximum_step(serde_json::from_value(input["maximum_step"].clone())?);
    let step = ctl.next_step_with_3d_arrival(
        start,
        end.point,
        serde_json::from_value(input["acceptable_range"].clone())?,
        LocomotionMode::Ground,
        serde_json::from_value(input["use_3d_arrival"].clone())?,
    );
    emit(
        m,
        &json!({"mode":"fresh_ground_plan","error":step.as_ref().err().map(|e|format!("{e:?}")),"next":step.ok().flatten().map(|s|s.next),"route":ctl.route_snapshot(),"geometry":ctl.geometry_snapshot()}),
    )
}

pub fn export(m: &ArgMatches, rows: &[Value]) -> Result<()> {
    let points = rows
        .iter()
        .filter_map(|v| serde_json::from_value::<wow_domain::Vec3>(v["to"].clone()).ok())
        .collect::<Vec<_>>();
    anyhow::ensure!(points.len() >= 2, "insufficient selected steps");
    let bytes = match val(m, "format").unwrap_or("json") {
        "svg" => {
            let min = points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
            let max = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
            let width = points.iter().map(|p| p.x - min).fold(0., f32::max) + 2.;
            let height = points.iter().map(|p| max - p.y).fold(0., f32::max) + 2.;
            let path = points
                .iter()
                .map(|p| format!("{},{}", 1. + p.x - min, 1. + max - p.y))
                .collect::<Vec<_>>()
                .join(" ");
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}"><title>Selected steps in game coordinates</title><polyline fill="none" stroke="teal" stroke-width="0.16" points="{path}"/></svg>"#).into_bytes()
        }
        "geojson" => serde_json::to_vec(
            &json!({"type":"LineString","space":"game_yards","coordinates":points.iter().map(|p|[p.x,p.y,p.z]).collect::<Vec<_>>()}),
        )?,
        "json" => serde_json::to_vec(&points)?,
        _ => bail!("invalid format"),
    };
    save(Path::new(need(m, "output")?), &bytes)?;
    emit(m, &json!({"selected_steps":points.len()}))
}
