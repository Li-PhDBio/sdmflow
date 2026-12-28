//! 窗口和表单的逻辑像素布局，绘图、滚动及键盘导航共用同一份几何信息。
use super::desk::Facts;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    #[default]
    Data,
    Sampling,
    Models,
    Projection,
    Results,
    Trees,
    Learning,
    Ensemble,
    Report,
    Method,
    AdvancedSampling,
    Config,
    Preview,
    Scores,
    Example,
    Help,
}
impl Page {
    pub fn tab(self) -> usize {
        use Page::*;
        match self {
            Sampling | AdvancedSampling => 1,
            Models | Trees | Learning | Ensemble | Report | Method => 2,
            Projection => 3,
            Results | Scores => 4,
            _ => 0,
        }
    }
    pub fn tab_page(n: usize) -> Self {
        [
            Self::Data,
            Self::Sampling,
            Self::Models,
            Self::Projection,
            Self::Results,
        ][n.min(4)]
    }
    pub fn detail(self) -> bool {
        self != Self::tab_page(self.tab())
    }
}
pub(super) const TABS: [&str; 5] = ["工程数据", "采样核查", "模型设置", "情景投影", "结果与报告"];
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
pub(super) fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}
impl Rect {
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn moved(self, y: i32) -> Self {
        Self {
            y: self.y + y,
            ..self
        }
    }
}
pub(super) enum Ink {
    Title,
    Section,
    Label,
    Note,
    Path,
    Accent,
    Card,
    Rule,
    Hero,
    Map,
}
pub(super) struct Element(pub Rect, pub Ink, pub String);
#[derive(Clone, Copy, Debug)]
pub(super) struct Control {
    pub id: i32,
    pub r: Rect,
    pub fixed: bool,
}
#[derive(Default)]
pub(super) struct Plan {
    pub width: i32,
    pub height: i32,
    pub top: i32,
    pub bottom: i32,
    pub rail: i32,
    pub side: i32,
    pub drawer: bool,
    pub total: i32,
    pub controls: Vec<Control>,
    pub elements: Vec<Element>,
    x: i32,
    y: i32,
    w: i32,
}
impl Plan {
    pub fn limit(&self) -> i32 {
        (self.total - self.bottom + self.top).max(0)
    }
    pub fn slot(&self, id: i32) -> Option<&Control> {
        self.controls.iter().find(|c| c.id == id)
    }
    fn fixed(&mut self, id: i32, r: Rect) {
        self.controls.push(Control { id, r, fixed: true })
    }
    fn item(&mut self, id: i32, r: Rect) {
        self.controls.push(Control {
            id,
            r,
            fixed: false,
        })
    }
    fn draw(&mut self, r: Rect, kind: Ink, s: impl Into<String>) {
        self.elements.push(Element(r, kind, s.into()))
    }
    fn title(&mut self, name: &str, sub: &str) {
        self.draw(rect(self.x, self.y, self.w, 38), Ink::Title, name);
        self.y += 43;
        self.note(sub);
        self.y += 6;
    }
    fn note(&mut self, text: &str) {
        let lines = (text
            .chars()
            .map(|c| if c.is_ascii() { 8 } else { 15 })
            .sum::<i32>()
            / (self.w - 8)
            + 1)
        .max(1);
        self.draw(rect(self.x, self.y, self.w, 23 * lines), Ink::Note, text);
        self.y += 23 * lines + 10;
    }
    fn heading(&mut self, name: &str) {
        self.y += 9;
        self.draw(rect(self.x, self.y, self.w, 25), Ink::Section, name);
        self.y += 34;
    }
    fn card(&mut self, h: i32) {
        self.draw(rect(self.x, self.y, self.w, h), Ink::Card, "");
    }
    fn rows(&mut self, rows: &[(&str, &str, &[(i32, i32)])]) {
        let mut heights = vec![];
        for (_, _, buttons) in rows {
            let w = buttons.iter().map(|(_, b)| b + 8).sum::<i32>();
            heights.push(if self.w - w < 200 { 110 } else { 68 });
        }
        self.card(heights.iter().sum());
        for (i, ((name, note, buttons), h)) in rows.iter().zip(heights).enumerate() {
            if i != 0 {
                self.draw(rect(self.x + 16, self.y, self.w - 32, 1), Ink::Rule, "");
            }
            let mut right = self.x + self.w - 16;
            let stacked = h > 68;
            for &(id, width) in buttons.iter().rev() {
                right -= width;
                self.item(
                    id,
                    rect(right, self.y + if stacked { 64 } else { 17 }, width, 34),
                );
                right -= 8;
            }
            let text_w = if stacked {
                self.w - 32
            } else {
                right - self.x - 23
            };
            self.draw(
                rect(self.x + 17, self.y + 11, text_w, 22),
                Ink::Label,
                *name,
            );
            self.draw(rect(self.x + 17, self.y + 36, text_w, 20), Ink::Path, *note);
            self.y += h;
        }
        self.y += 12;
    }
    fn fields(&mut self, items: &[(i32, &str)], max: i32) {
        let cols = max.min((self.w - 16) / 196).max(1).min(items.len() as i32);
        let n = (items.len() as i32 + cols - 1) / cols;
        self.card(20 + 74 * n);
        for (i, &(id, text)) in items.iter().enumerate() {
            let i = i as i32;
            let x = self.x + 16 + (self.w - 16) * (i % cols) / cols;
            let w = (self.w - 16) / cols - 16;
            let y = self.y + 12 + (i / cols) * 74;
            if !text.is_empty() {
                self.draw(rect(x, y, w, 22), Ink::Label, text);
            }
            self.item(
                id,
                rect(x, y + if text.is_empty() { 11 } else { 26 }, w, 31),
            );
        }
        self.y += 32 + 74 * n;
    }
    fn actions(&mut self, buttons: &[(i32, i32)]) {
        let mut x = self.x;
        for &(id, w) in buttons {
            if x + w > self.x + self.w {
                x = self.x;
                self.y += 45;
            }
            self.item(id, rect(x, self.y, w, 35));
            x += w + 10;
        }
        self.y += 48;
    }
    fn models(&mut self) {
        let cols = (self.w / 116).clamp(3, 7);
        let n = (14 + cols - 1) / cols;
        self.card(n * 36 + 22);
        for i in 0..14 {
            self.item(
                30 + i,
                rect(
                    self.x + 16 + i % cols * (self.w - 20) / cols,
                    self.y + 11 + i / cols * 36,
                    (self.w - 20) / cols - 4,
                    32,
                ),
            );
        }
        self.y += n * 36 + 34;
    }
    fn build(&mut self, p: Page, d: &Facts) {
        use Page::*;
        match p {
            Data => {
                let compact = self.bottom - self.top < 298;
                if compact {
                    self.y = self.top + 8;
                    self.draw(rect(self.x, self.y, self.w, 34), Ink::Title, "工程数据");
                    self.y += 40;
                } else {
                    self.title("工程数据", "导入一个物种的观测记录，选择环境变量来源。");
                }
                let (x, y, w) = (self.x, self.y, self.w);
                let card_h = if compact { 108 } else { 166 };
                self.draw(rect(x, y, w, card_h), Ink::Hero, "");
                if !compact {
                    self.draw(rect(x + 24, y + 22, w - 58, 21), Ink::Accent, "观测记录");
                }
                self.draw(
                    rect(x + 24, y + if compact { 6 } else { 46 }, w * 2 / 3, 29),
                    Ink::Section,
                    if d.csv.is_empty() {
                        "添加物种记录"
                    } else {
                        &d.csv
                    },
                );
                self.draw(
                    rect(x + 24, y + if compact { 36 } else { 78 }, w * 2 / 3, 22),
                    Ink::Path,
                    if d.csv.is_empty() {
                        "拖入 UTF-8 编码的 CSV 文件"
                    } else {
                        &d.sample
                    },
                );
                let by = y + if compact { 62 } else { 111 };
                self.item(1, rect(x + 24, by, 128, 35));
                self.item(
                    if d.csv.is_empty() { 171 } else { 162 },
                    rect(x + 162, by, 107, 35),
                );
                self.y += card_h + 17;
                self.heading("数据类型");
                self.rows(&[
                    ("响应类型", "根据调查记录选择", &[(11, 180)]),
                    (
                        "环境变量来源",
                        if d.table {
                            "使用记录表里的数值列"
                        } else {
                            "支持 GeoTIFF 或 var_ 表格列"
                        },
                        &[(159, 90), (160, 84)],
                    ),
                ]);
                self.heading(if d.table {
                    "表格变量"
                } else {
                    "环境图层"
                });
                self.rows(&[
                    (
                        if d.table {
                            "预测变量"
                        } else {
                            "当前环境"
                        },
                        &d.layers,
                        &[(2, 118)],
                    ),
                    (
                        "独立评估集",
                        &d.evaluation,
                        if d.evaluation.is_empty() {
                            &[(51, 110)]
                        } else {
                            &[(51, 110), (52, 60)]
                        },
                    ),
                    (
                        "研究区掩膜",
                        &d.mask,
                        if d.mask.is_empty() {
                            &[(6, 112)]
                        } else {
                            &[(6, 112), (7, 60)]
                        },
                    ),
                ]);
                if !d.csv.is_empty() {
                    self.actions(&[(171, 135)]);
                }
                if self.slot(169).is_none() {
                    self.actions(&[(169, 142)]);
                }
                if self.slot(168).is_none() {
                    self.actions(&[(168, 142)]);
                }
                if self.slot(158).is_none() {
                    self.actions(&[(158, 146)]);
                }
                if self.slot(161).is_none() {
                    self.actions(&[(161, 146)]);
                }
            }
            Sampling => {
                self.title(
                    "采样核查",
                    "确定背景点与验证分组。可先导出样本和分折，核对后再建模。",
                );
                self.actions(&[(133, 182), (127, 158)]);
                self.heading("交叉验证");
                self.fields(
                    &[
                        (12, "划分方法"),
                        (13, "折数"),
                        (45, "验证重复次数"),
                        (46, "训练集比例"),
                        (89, "分层依据"),
                        (19, "随机种子"),
                    ],
                    3,
                );
                self.heading("背景与空间筛选");
                self.fields(
                    &[
                        (15, "背景抽样方法"),
                        (16, "背景数量"),
                        (44, "背景组数"),
                        (22, "最小距离 (km)"),
                        (23, "最大距离 (km)"),
                        (25, "稀疏距离 (km)"),
                        (24, ""),
                        (14, "样本权重"),
                    ],
                    3,
                );
                self.note("背景点设置用于出现点数据。使用实测有无记录时不再抽取背景点。");
            }
            AdvancedSampling => {
                self.title("高级采样", "按组指定背景数量、抽样优先级和模型分配。");
                self.actions(&[(133, 176), (134, 148), (136, 156), (140, 164)]);
                self.fields(
                    &[(128, ""), (130, "栅格聚合倍数"), (132, "独立背景随机种子")],
                    3,
                );
                self.fields(
                    &[
                        (129, "各组背景数量，用逗号分隔，留空沿用普通设置"),
                        (131, "优先列名或掩膜路径，清空即可移除"),
                    ],
                    1,
                );
                self.actions(&[(139, 148)]);
                self.note(
                    "按从左到右的顺序覆盖稀有类别。掩膜中 1 表示优先，0 或 NoData 留待后续抽样。",
                );
                self.fields(&[(135, "按模型指定背景组 · JSON")], 1);
            }
            Models => {
                self.title(
                    "模型设置",
                    "选择可用的基础模型。灰色选项与当前响应不兼容，或缺少对应组件。",
                );
                self.heading("基础模型");
                self.models();
                self.heading("训练方式");
                self.fields(&[(122, ""), (141, "")], 2);
                self.fields(&[(142, "DNN 训练方案"), (143, "并行训练任务上限")], 2);
                self.note(if d.cito {
                    "固定 cito 使用两层各 50 个单元，跳过 DNN 宽度搜索。其他模型仍可调参。"
                } else {
                    "新工程默认手动参数。参考方案按算法应用。MAXENT 单独运行。"
                });
                self.actions(&[(121, 154), (54, 147), (76, 156), (94, 156), (116, 172)]);
                self.heading("拟合与评估");
                self.fields(
                    &[
                        (20, "GLM 岭惩罚"),
                        (21, "SRE 分位数"),
                        (26, "树数量"),
                        (27, "树深"),
                        (28, "重要性置换次数"),
                        (47, ""),
                    ],
                    3,
                );
                self.heading("集成与阈值");
                self.fields(
                    &[
                        (17, "集成方法"),
                        (53, "集成分组"),
                        (18, "二值阈值"),
                        (29, "最低 AUC，可留空"),
                        (75, ""),
                    ],
                    3,
                );
            }
            Projection => {
                self.title(
                    "情景投影",
                    "添加与训练变量同名的环境层。仅在网格一致时计算范围变化。",
                );
                self.rows(&[
                    ("投影情景", &d.scenarios, &[(8, 112), (9, 95)]),
                    ("输出网格模板", &d.template, &[(137, 122), (138, 60)]),
                ]);
                self.fields(&[(93, "网格对齐与重采样")], 1);
                self.note("投影坐标输入请选择最邻近或双线性。分类变量与掩膜始终采用最邻近。");
                self.heading("已有模型");
                self.rows(&[
                    ("加载模型投影", "选择 models.json 和新环境层", &[(48, 138)]),
                    ("重新组合成员", "筛选已有拟合并重新投影", &[(94, 158)]),
                ]);
            }
            Results => {
                self.title(
                    "结果与报告",
                    if d.ready {
                        "当前任务已完成，可查看输出文件和诊断结果。"
                    } else {
                        "尚无可用结果。完成计算，或打开结果目录中的 project.json。"
                    },
                );
                self.actions(&[
                    (49, 106),
                    (50, 148),
                    (164, 114),
                    (104, 110),
                    (110, 138),
                    (167, 110),
                ]);
                self.rows(&[("结果位置", &d.output, &[(157, 124)])]);
                if d.ready {
                    self.heading("运行摘要");
                    self.note(&d.summary);
                    if d.has_map {
                        self.card(264);
                        self.draw(
                            rect(self.x + 14, self.y + 12, self.w - 28, 235),
                            Ink::Map,
                            "",
                        );
                        self.y += 277;
                        self.note("适生性预览从浅色到深色表示由低到高，灰色为无数据。点击“查看地图”读取具体像元。");
                    }
                    if !d.metrics.is_empty() {
                        self.heading(if d.batch {
                            "集成模型 · 各次有效评分均值"
                        } else {
                            "集成模型 · 折外汇总（描述性）"
                        });
                        let cols = ((self.w - 24) / 184).clamp(2, 4);
                        let cell = (self.w - 24) / cols;
                        let height = 22 + 32 * (d.metrics.len() as i32 + cols - 1).div_euclid(cols);
                        self.card(height);
                        for (i, label) in d.metrics.iter().enumerate() {
                            let i = i as i32;
                            self.draw(
                                rect(
                                    self.x + 14 + i % cols * cell,
                                    self.y + 11 + i / cols * 32,
                                    cell - 6,
                                    27,
                                ),
                                Ink::Label,
                                label,
                            );
                        }
                        self.y += height + 13;
                    }
                }
                self.heading("工程归档");
                self.actions(&[(136, 156), (140, 160), (116, 175)]);
            }
            Trees => {
                self.title(
                    "公式与树参数",
                    "设置模型公式、分类变量、响应曲线及各类树模型的细节。",
                );
                self.actions(&[(121, 157), (76, 156), (94, 156)]);
                self.fields(
                    &[
                        (55, "GLM 公式"),
                        (56, "交互深度 · 0 至 2"),
                        (57, "曲线固定值"),
                        (58, ""),
                        (114, "单变量曲线点数"),
                        (115, "双变量曲面边长"),
                    ],
                    3,
                );
                self.fields(&[(59, "分类环境变量名，用逗号分隔，类别为整数")], 1);
                self.heading("分类树与提升树");
                self.fields(
                    &[
                        (62, "CTA 复杂度代价"),
                        (63, "CTA 最大深度"),
                        (64, "CTA 最小分裂数"),
                        (65, "CTA 叶节点下限"),
                        (112, "CTA 交叉验证折数"),
                        (66, "GBM 树深"),
                        (67, "GBM 叶节点下限"),
                        (68, "GBM 行抽样比例"),
                        (69, "GBM 学习率"),
                    ],
                    3,
                );
                self.heading("森林与二阶树");
                self.fields(
                    &[
                        (60, "候选变量数，空为自动"),
                        (61, "叶节点下限"),
                        (70, "行抽样比例"),
                        (71, "学习率"),
                        (72, "分裂惩罚 γ"),
                        (73, "L2 惩罚 λ"),
                        (74, "置信区间 α"),
                    ],
                    3,
                );
            }
            Learning => {
                self.title(
                    "其他模型与调参",
                    "调参仅在训练子集内运行，最终参数见每折报告。",
                );
                self.fields(
                    &[
                        (77, "GAM 平滑度"),
                        (78, "MARS 惩罚"),
                        (79, "FDA 惩罚"),
                        (80, "MAXNET 惩罚"),
                        (81, "MAXENT 惩罚"),
                        (82, "MAXENT 最大迭代数"),
                    ],
                    3,
                );
                self.heading("神经网络");
                if d.cito {
                    self.note(&format!("当前 DNN 使用固定 cito，隐层为 50、50，学习率为 {}。下方保留手动设置，切换训练方案后使用。",if d.lower{"0.001"}else{"0.01"}));
                }
                self.fields(
                    &[
                        (83, "ANN 隐层单元"),
                        (84, "DNN 隐层，逗号分隔"),
                        (85, "学习率"),
                        (86, "权重衰减"),
                        (87, "批大小"),
                        (88, "轮数，留空自动"),
                        (113, "回归损失函数"),
                    ],
                    3,
                );
                self.heading("内层调参");
                self.fields(&[(47, ""), (90, "调参指标")], 2);
                self.fields(&[(91, "候选网格 JSON，留空使用默认值")], 1);
                self.actions(&[(92, 157), (121, 157)]);
            }
            Method => {
                self.title(
                    "参数预设与校准",
                    "默认使用手动参数。参考方案用于配对比较，Bigboss 仅保留旧工程兼容。",
                );
                self.fields(&[(122, ""), (141, "")], 2);
                self.fields(
                    &[
                        (142, "DNN 训练方案"),
                        (143, "并行训练任务上限"),
                        (124, "目标出现比例"),
                        (125, ""),
                        (123, "有序分类预测方式"),
                    ],
                    2,
                );
                self.note("固定 cito 方案跳过宽度搜索。并行数受可用处理器和估计内存限制。");
                self.rows(&[("输出网格模板", &d.template, &[(137, 125), (138, 60)])]);
                self.actions(&[(126, 168), (76, 165), (94, 165)]);
            }
            Ensemble => {
                self.title(
                    "集成成员与筛选",
                    "误差指标使用上限，BIAS 使用偏离 1 的最大距离，其余分数使用下限。",
                );
                self.actions(&[(102, 206), (103, 148), (144, 111), (116, 167)]);
                self.fields(
                    &[
                        (95, "成员来源"),
                        (96, "筛选指标"),
                        (97, "评分数据集"),
                        (98, "筛选阈值"),
                        (99, "权重衰减"),
                    ],
                    3,
                );
                self.fields(
                    &[
                        (100, "成员名称，用逗号分隔，留空使用全部"),
                        (101, "自定义评分 JSON"),
                    ],
                    1,
                );
                self.note(
                    "成员按拟合编号匹配，例如 PA1_RUN1_GLM。重组将读入已保存的拟合和指定的环境层。",
                );
            }
            Report => {
                self.title(
                    "ODMAP 研究信息",
                    "切换字段时保留内容。未填写的手动字段将在导出报告中标记为待补充。",
                );
                self.fields(&[(117, "报告字段")], 1);
                self.actions(&[(119, 115), (120, 115)]);
                let height = (self.bottom - self.top - 32).clamp(110, 198);
                self.item(118, rect(self.x, self.y, self.w, height));
                self.y += height + 17;
                self.note(&format!(
                    "已填写 {} / 41 个手动字段。分享前请核对作者、联系方式与数据权限。",
                    d.filled
                ));
            }
            Example => {
                self.y = self.top + 16;
                self.draw(
                    rect(self.x, self.y, self.w, 36),
                    Ink::Title,
                    "欧洲冷杉 · Abies alba",
                );
                self.y += 42;
                self.note("上奥地利州  ·  GBIF 观测数据  ·  3 个气候变量");
                self.actions(&[(172, 186), (173, 188)]);
                self.note(
                    "第一次使用，点击“选择目录并打开”。软件会在所选文件夹新建副本，无需联网。",
                );
                self.heading("两种练习数据");
                self.note("内置 CHELSA 2.1 · 234 个出现点、1,000 个背景点。气候期为 1981–2010 年，网格为 1 角分。");
                self.note("本地 WorldClim 2.1 · 76 个出现点、400 个背景点。气候期为 1970–2000 年，网格为 2.5 角分。选择已解压的 wc2.1_2.5m_bio_1.tif，另需同目录的 bio_7 和 bio_12 原始文件。");
                self.note("两种练习使用同一批原始记录，网格大小不同，按网格去重后的样本数也不同。");
                self.heading("第一次建模");
                self.rows(&[
                    (
                        "1    核对数据",
                        "在“工程数据”预览物种、经纬度和 GBIF 编号。",
                        &[],
                    ),
                    (
                        "2    检查采样",
                        "仅核查并导出分折，检查出现点与随机背景点。",
                        &[],
                    ),
                    (
                        "3    开始建模",
                        "保留 GLM 和 SRE，点击“开始建模 / 续跑”。",
                        &[],
                    ),
                    (
                        "4    查看结果",
                        "比较折外 AUCroc 和 TSS，查看适生性图和变量重要性。",
                        &[],
                    ),
                ]);
                self.heading("数据来源与限制");
                self.note("GBIF · ZOBODAT，1998–2000 年人工观测，CC0 1.0。定位不确定性不超过 1,000 米，每个网格只保留一个点。");
                self.note("变量为年平均气温、气温年较差和年降水量，州界来自 Natural Earth。CHELSA 使用 CC0 许可。WorldClim 需自备，未经许可不可再分发。");
                self.note("背景点不代表实测缺失。记录分布不均，随机五折成绩可能偏高。仅供学习，不能据此判定物种的实际分布。");
                self.note("副本里的 README.md 包含操作练习和引用。原始记录号、筛选统计及图层校验值见 sources 文件夹。");
            }
            Help | Preview | Config | Scores => {
                let (name, hint) = match p {
                    Help => (
                        "操作说明",
                        "可以用 Alt + 1 至 5 在五个步骤间切换，Esc 返回。",
                    ),
                    Scores => (
                        "折外评分",
                        "独立查看所选文件的分数，未与当前工程匹配，不参与模型选择。",
                    ),
                    Preview => (
                        "记录预览",
                        "显示记录表开头的真实字段和样本。完整检查请运行采样核查。",
                    ),
                    _ => (
                        "查看配置",
                        "当前工程的输入和设置。逐折实际参数请查阅建模报告。",
                    ),
                };
                self.title(name, hint);
                let height = (self.bottom - self.y - 36)
                    .max(165)
                    .min((self.bottom - self.top - 30).max(110));
                self.item(163, rect(self.x, self.y, self.w, height));
                self.y += height + 18;
            }
        }
    }
    pub fn make(width: i32, height: i32, p: Page, inspector: Option<bool>, d: &Facts) -> Self {
        let width = width.max(456);
        let height = height.max(320);
        let rail = if width >= 820 {
            if width >= 1200 {
                204
            } else {
                172
            }
        } else {
            0
        };
        let open = inspector.unwrap_or(width >= 1160);
        let drawer = open && width < 1160;
        let side = if !open {
            0
        } else if drawer {
            width - rail
        } else {
            266
        };
        let top = if rail == 0 { 108 } else { 68 };
        let bottom = height - 48;
        let avail = width - rail - if drawer { 0 } else { side };
        let pad = if avail >= 810 {
            42
        } else if avail >= 580 {
            24
        } else {
            16
        };
        let w = (avail - 2 * pad).min(930);
        let mut a = Self {
            width,
            height,
            rail,
            side,
            drawer,
            top,
            bottom,
            x: rail + (avail - w) / 2,
            w,
            y: top + 26,
            ..Default::default()
        };
        if rail > 0 {
            for i in 0..5 {
                a.fixed(150 + i, rect(13, 102 + i * 45, rail - 26, 40));
            }
            if bottom > 492 {
                a.fixed(169, rect(13, bottom - 138, rail - 26, 38));
            }
            if bottom > 447 {
                a.fixed(168, rect(13, bottom - 94, rail - 26, 38));
            }
            if bottom > 396 {
                a.fixed(158, rect(13, bottom - 50, rail - 26, 38));
            }
        } else {
            for i in 0..5 {
                a.fixed(
                    150 + i,
                    rect(7 + i * (width - 14) / 5, 61, (width - 14) / 5 - 2, 38),
                );
            }
        }
        let mut right = width - 16;
        let mut tool = |id, w| {
            right -= w;
            a.fixed(id, rect(right, 15, w, 35));
            right -= 9;
        };
        if d.busy {
            tool(10, 110)
        } else if p.detail() {
            tool(165, 93)
        } else if matches!(p, Page::Data | Page::Sampling) {
            tool(156, 112)
        } else {
            tool(3, 135)
        }
        tool(155, 40);
        if width - rail >= 630 {
            tool(161, 94)
        }
        tool(5, if width - rail >= 540 { 90 } else { 65 });
        tool(4, if width - rail >= 540 { 90 } else { 65 });
        if side > 0 {
            a.fixed(166, rect(width - 46, top + 13, 31, 31));
        }
        if drawer {
            a.total = 0;
        } else {
            a.build(p, d);
            a.total = a.y + 10 - top;
            if a.limit() <= 8 {
                a.total = bottom - top;
            }
            if a.limit() > 0 {
                a.fixed(170, rect(width - side - 14, top, 14, bottom - top));
            }
        }
        if !d.busy && matches!(p, Page::Data | Page::Sampling) && !drawer {
            a.fixed(3, rect(width - 156, bottom + 7, 136, 34));
        }
        if p != Page::Results || drawer {
            a.fixed(
                157,
                rect(
                    rail + 12,
                    bottom + 6,
                    width
                        - rail
                        - if a.slot(3).is_some_and(|c| c.r.y > bottom) {
                            182
                        } else {
                            24
                        },
                    36,
                ),
            );
        }
        a
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_workstation_shows_sample_entry_without_scrolling() {
        for w in [456, 485, 798, 1000, 1180, 1440] {
            for h in [320, 352, 401, 540, 710, 850] {
                let p = Plan::make(w, h, Page::Data, None, &Facts::default());
                for id in [1, 171] {
                    let r = p.slot(id).expect("missing button on first use").r;
                    assert!(r.y >= p.top && r.bottom() <= p.bottom, "{id} at {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn workspace_actions_are_reachable_at_all_breakpoints() {
        use Page::*;
        for width in [
            456, 480, 560, 640, 810, 819, 820, 980, 1159, 1160, 1200, 1300, 1440, 2560,
        ] {
            let mut ids = std::collections::BTreeSet::new();
            for height in [360, 480, 820, 1024] {
                for p in [
                    Data,
                    Sampling,
                    Models,
                    Projection,
                    Results,
                    Trees,
                    Learning,
                    Ensemble,
                    Report,
                    Method,
                    AdvancedSampling,
                    Preview,
                    Scores,
                    Example,
                    Help,
                    Config,
                ] {
                    for busy in [false, true] {
                        let d = Facts {
                            busy,
                            csv: "资料.csv".into(),
                            mask: "mask.tif".into(),
                            evaluation: "外部.csv".into(),
                            ..Default::default()
                        };
                        let a = Plan::make(width, height, p, None, &d);
                        assert!(a
                            .elements
                            .iter()
                            .all(|e| e.0.y >= a.top && e.0.bottom() <= a.top + a.total));
                        for (i, c) in a.controls.iter().enumerate() {
                            ids.insert(c.id);
                            let r = c.r;
                            assert!(
                                r.x >= 0
                                    && r.right() <= width
                                    && r.w > 0
                                    && r.y >= 0
                                    && if c.fixed {
                                        r.bottom() <= height
                                    } else {
                                        r.y >= a.top && r.bottom() <= a.total + a.top
                                    },
                                "{p:?} {width} {height} {c:?}"
                            );
                            for o in &a.controls[..i] {
                                assert_ne!(c.id, o.id, "duplicate on {p:?}");
                                if c.fixed != o.fixed {
                                    continue;
                                }
                                let q = o.r;
                                assert!(
                                    c.fixed || r.h + 24 <= a.bottom - a.top,
                                    "{p:?} {width} {height} keyboard cannot show {c:?}"
                                );
                                assert!(
                                    r.right() <= q.x
                                        || q.right() <= r.x
                                        || r.bottom() <= q.y
                                        || q.bottom() <= r.y,
                                    "{width} {height} {p:?} {o:?} {c:?}"
                                );
                            }
                        }
                    }
                }
            }
            for id in [167, 168, 169, 171, 172, 173] {
                assert!(ids.contains(&id));
            }
            for id in (1..=144).filter(|i| !matches!(i, 105..=109 | 111)) {
                assert!(ids.contains(&id), "missing {id} at {width}");
            }
        }
    }
}
