//! ENMeval is a presence-background design. Keep these controls independent of
//! pseudoabsence replicates, biomod2 weighting and general algorithm searches.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub algorithm: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taxon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_file: Option<PathBuf>,
    pub partitions: String,
    pub orientation: String,
    pub aggregation: Vec<usize>,
    pub kfolds: usize,
    pub fc: Vec<String>,
    pub rm: Vec<f64>,
    pub output: String,
    pub validation_bg: String,
    pub abs_auc_diff: bool,
    pub do_clamp: bool,
    pub clamp_left: Option<Vec<String>>,
    pub clamp_right: Option<Vec<String>>,
    pub add_presences: bool,
    pub bioclim_tails: Vec<i8>,
    pub tails_grid: Vec<Vec<i8>>,
    pub predictions: bool,
    pub overlap: bool,
    pub mess: bool,
    pub mess_maps: bool,
    pub curve_type: usize,
    pub curve_expansion: f64,
    pub mess_reference: String,
    pub aicc_domain: String,
    pub rank_by: String,
    pub null_iterations: usize,
    pub null_candidate: Option<usize>,
    pub remove_duplicates: bool,
    pub na_rm: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            algorithm: "maxnet".into(),
            taxon: None,
            background_file: None,
            partitions: "block".into(),
            orientation: "lat_lon".into(),
            aggregation: vec![2],
            kfolds: 5,
            fc: vec!["L".into(), "LQ".into(), "LQH".into()],
            rm: vec![1.],
            output: "cloglog".into(),
            validation_bg: "full".into(),
            abs_auc_diff: true,
            do_clamp: true,
            clamp_left: None,
            clamp_right: None,
            add_presences: true,
            bioclim_tails: vec![],
            tails_grid: vec![],
            predictions: true,
            overlap: false,
            mess: false,
            mess_maps: false,
            curve_type: 1,
            curve_expansion: 0.025,
            mess_reference: "occurrences".into(),
            aicc_domain: "auto".into(),
            rank_by: "auto".into(),
            null_iterations: 0,
            null_candidate: None,
            remove_duplicates: true,
            na_rm: true,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Setting {
    pub id: usize,
    pub fc: Option<String>,
    pub rm: Option<f64>,
    pub tails: Vec<i8>,
}
impl Setting {
    pub fn label(&self) -> String {
        match (&self.fc, self.rm) {
            (Some(fc), Some(rm)) => format!("fc.{fc}_rm.{rm}"),
            _ => format!(
                "tails.{}",
                self.tails
                    .iter()
                    .map(i8::to_string)
                    .collect::<Vec<_>>()
                    .join(".")
            ),
        }
    }
}

impl Options {
    pub(super) fn check(&self, p: &Project) -> Result<()> {
        if !matches!(self.algorithm.as_str(), "maxnet" | "maxent.jar" | "bioclim") {
            return Err("SDMFLOW_ENM_ALGORITHM: 请选择 maxnet、maxent.jar 或 bioclim".into());
        }
        if !matches!(
            self.partitions.as_str(),
            "block"
                | "randomkfold"
                | "jackknife"
                | "checkerboard"
                | "checkerboard1"
                | "checkerboard2"
                | "none"
                | "testing"
                | "user"
        ) || !matches!(
            self.orientation.as_str(),
            "lat_lon" | "lon_lat" | "lat_lat" | "lon_lon"
        ) || !(2..=100).contains(&self.kfolds)
        {
            return Err("SDMFLOW_ENM_PARTITION: 分区、方向或折数无效".into());
        }
        if self.taxon.as_deref().is_some_and(|v| {
            v.trim().is_empty() || v.len() > 512 || v.trim() != v || v.chars().any(char::is_control)
        }) {
            return Err("SDMFLOW_SPECIES: 请提供去除首尾空白的物种名".into());
        }
        if p.bias_layer.is_some()
            && self.background_file.is_none()
            && p.response == "presence"
            && self.algorithm != "bioclim"
            && (self.aicc_domain == "background"
                || (p.layers.is_empty() && self.aicc_domain == "auto"))
        {
            return Err("SDMFLOW_ENM_BIASED_BACKGROUND: 调查强度加权样本不能充当等权背景似然域，请改用栅格全域或关闭 AICc".into());
        }
        if self.partitions != "user" && (self.partitions == "testing") != p.evaluation.is_some() {
            return Err(
                "SDMFLOW_ENM_TESTING: testing 需要独立发生记录表，user 可选带折号的独立表，其他分区请留空".into(),
            );
        }
        if !p.binary() || p.weights == "user" || p.prevalence.is_some() {
            return Err("SDMFLOW_ENM_RESPONSE: 仅支持未经加权的发生记录与背景点".into());
        }
        let spatial = matches!(
            self.partitions.as_str(),
            "block" | "checkerboard" | "checkerboard1" | "checkerboard2" | "user"
        );
        if !matches!(self.validation_bg.as_str(), "partition" | "full")
            || self.validation_bg == "partition" && !spatial
        {
            return Err("SDMFLOW_ENM_VALIDATION_BG: 非空间验证只能使用完整背景".into());
        }
        if self.partitions == "user"
            && self.background_file.is_none()
            && p.response == "presence"
            && p.pseudo_absence != "user"
            && self.validation_bg == "partition"
        {
            return Err("SDMFLOW_ENM_USER_BG: 分区背景需要输入带 fold 组号的背景点".into());
        }
        if !self.do_clamp && (self.clamp_left.is_some() || self.clamp_right.is_some()) {
            return Err("SDMFLOW_ENM_CLAMP: 请先启用环境限幅".into());
        }
        if !matches!(
            self.output.as_str(),
            "cloglog" | "logistic" | "exponential" | "raw" | "link"
        ) || !matches!(self.mess_reference.as_str(), "background" | "occurrences")
            || !matches!(
                self.aicc_domain.as_str(),
                "auto" | "raster" | "background" | "none"
            )
            || self.aicc_domain == "raster" && p.layers.is_empty()
        {
            return Err("SDMFLOW_ENM_OUTPUT: 预测尺度、MESS 参照或 AICc 计算域无效".into());
        }
        if self.output == "link" && self.overlap && self.algorithm != "bioclim" {
            return Err("SDMFLOW_ENM_OVERLAP: link 为对数值，重叠度需要非负的预测尺度".into());
        }
        if !matches!(
            self.rank_by.as_str(),
            "auto"
                | "aicc"
                | "auc_val"
                | "auc_diff"
                | "or_10p"
                | "or_mtp"
                | "cbi_val"
                | "auc_train"
        ) || self.rank_by == "aicc"
            && (self.aicc_domain == "none" || self.algorithm == "bioclim")
            || self.partitions == "none"
                && !matches!(self.rank_by.as_str(), "auto" | "auc_train" | "aicc")
            || self.rank_by == "cbi_val" && self.partitions == "jackknife"
        {
            return Err("SDMFLOW_ENM_RANK: 此设计无法使用所选排序指标".into());
        }
        if !(1..=2).contains(&self.curve_type) || !(0. ..=0.5).contains(&self.curve_expansion) {
            return Err("SDMFLOW_ENM_CURVE: 响应曲线类型为 1 或 2，扩展比例应在 0 到 0.5".into());
        }
        if self.mess_maps
            && (!self.mess
                || p.layers.is_empty()
                || matches!(self.partitions.as_str(), "none" | "jackknife")
                || self.mess_reference == "background"
                    && matches!(self.partitions.as_str(), "randomkfold" | "testing"))
        {
            return Err(
                "SDMFLOW_ENM_MESS_MAPS: 逐区环境相似性地图需要栅格、有效分区和对应的参考样本"
                    .into(),
            );
        }
        if self.null_iterations > 999 || self.null_iterations == 1 {
            return Err("SDMFLOW_ENM_NULL_LIMIT: 零模型重复次数取 0 或 2 到 999".into());
        }
        Ok(())
    }

    pub(super) fn candidates(&self, names: &[String], factors: &[String]) -> Result<Vec<Setting>> {
        for axis in [self.clamp_left.as_ref(), self.clamp_right.as_ref()]
            .into_iter()
            .flatten()
        {
            let mut seen = HashSet::new();
            if axis
                .iter()
                .any(|n| !names.contains(n) || factors.contains(n) || !seen.insert(n))
            {
                return Err("SDMFLOW_ENM_CLAMP: 限幅方向含未知、重复或非连续变量".into());
            }
        }
        let mut settings = Vec::new();
        if self.algorithm == "bioclim" {
            if !factors.is_empty() {
                return Err("SDMFLOW_BIOCLIM_FACTOR: BIOCLIM 需要连续变量".into());
            }
            if !self.tails_grid.is_empty() && !self.bioclim_tails.is_empty() {
                return Err("SDMFLOW_BIOCLIM_TAILS: 单个方案与候选网格不能同时指定".into());
            }
            let grid = if self.tails_grid.is_empty() {
                std::slice::from_ref(&self.bioclim_tails)
            } else {
                &self.tails_grid
            };
            let mut seen = HashSet::new();
            for tails in grid {
                let tails = match tails.as_slice() {
                    [] => vec![0; names.len()],
                    [v] => vec![*v; names.len()],
                    _ => tails.clone(),
                };
                if tails.len() != names.len()
                    || tails.iter().any(|&t| !(-1..=1).contains(&t))
                    || !seen.insert(tails.clone())
                {
                    return Err("SDMFLOW_BIOCLIM_TAILS: 请逐变量指定 -1、0、1，方案不可重复".into());
                }
                settings.push(Setting {
                    id: settings.len() + 1,
                    fc: None,
                    rm: None,
                    tails,
                });
            }
        } else {
            if self.fc.len().saturating_mul(self.rm.len()) > 64 {
                return Err("SDMFLOW_ENM_LIMIT: 最多 64 个候选模型".into());
            }
            let mut seen = HashSet::new();
            // expand.grid in R changes its first column first.
            for &rm in &self.rm {
                for fc in &self.fc {
                    if !rm.is_finite()
                        || rm <= 0.
                        || fc.is_empty()
                        || !"LQHPT".chars().filter(|&c| fc.contains(c)).eq(fc.chars())
                        || !seen.insert((fc, rm.to_bits()))
                    {
                        return Err("SDMFLOW_ENM_GRID: 特征类按 LQHPT 排列，正则化倍数为正，候选组合不可重复".into());
                    }
                    settings.push(Setting {
                        id: settings.len() + 1,
                        fc: Some(fc.clone()),
                        rm: Some(rm),
                        tails: vec![],
                    });
                }
            }
        }
        if !(1..=64).contains(&settings.len())
            || self
                .null_candidate
                .is_some_and(|v| v == 0 || v > settings.len())
        {
            return Err("SDMFLOW_ENM_GRID: 需要 1 到 64 个候选模型，零模型编号必须在其中".into());
        }
        Ok(settings)
    }
}
